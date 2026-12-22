use sequence_core::event::{AgentEvent, StepKind, StepStatus};
use sequence_core::proof::{redact, REDACTED};
use sequence_core::runlog::{self, Kind, RunLog, BLOB_MIN};
use sequence_core::store::Message;

fn tmp(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "seq-runlog-{name}-{}-{}",
        std::process::id(),
        uniq()
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn step(status: StepStatus, id: &str, output: Option<&str>) -> AgentEvent {
    AgentEvent::Step {
        kind: StepKind::Term,
        label: "bash".into(),
        target: "ls".into(),
        status,
        id: Some(id.into()),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        place: None,
        output: output.map(str::to_string),
        output_bytes: output.map(|s| s.len() as u64),
        tool: None,
        result: None,
    }
}

/// A tool call's record keeps the MCP server and tool its step said, and its result's too; a step with none keeps
/// none; a record written before the field reads back with none and loses nothing else.
#[test]
fn a_records_tool_is_kept_and_an_older_record_has_none() {
    let root = tmp("tool");
    let log = RunLog::open(&root).unwrap();
    let web = sequence_core::StepTool {
        server: "seqc_web_search".into(),
        tool: "firecrawl_scrape".into(),
    };
    for status in [StepStatus::Running, StepStatus::Done] {
        let mut ev = step(status, "t1", Some("ok"));
        if let AgentEvent::Step { tool, .. } = &mut ev {
            *tool = Some(web.clone());
        }
        log.append(7, runlog::from_event("claude", &ev).unwrap())
            .unwrap();
    }
    log.append(
        7,
        runlog::from_event("claude", &step(StepStatus::Running, "t2", None)).unwrap(),
    )
    .unwrap();
    let recs = log.read(7, 1, None).unwrap();
    let tools: Vec<_> = recs.iter().map(|r| r.tool.clone()).collect();
    assert_eq!(tools, [Some(web.clone()), Some(web), None]);
    let old = r#"{"seq":3,"ts":5,"kind":"tool_call","provider":"claude","id":"t3","name":"Read the page","text":"https://example.com"}"#;
    let rec: runlog::Record = serde_json::from_str(old).unwrap();
    assert_eq!(
        (rec.tool, rec.name.as_str(), rec.text.as_str(), rec.seq),
        (None, "Read the page", "https://example.com", 3)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_thread_appends_one_jsonl_line_per_record() {
    let root = tmp("append");
    let log = RunLog::open(&root).unwrap();
    assert_eq!(
        log.append(7, runlog::user_record("claude", "fix the bug"))
            .unwrap(),
        1
    );
    assert_eq!(
        log.append(
            7,
            runlog::from_event(
                "claude",
                &AgentEvent::Text {
                    delta: "done".into(),
                    phase: None
                }
            )
            .unwrap()
        )
        .unwrap(),
        2
    );
    let recs = log.read(7, 1, None).unwrap();
    assert_eq!(recs.len(), 2);
    assert_eq!(recs[0].kind, Kind::User);
    assert_eq!(recs[0].text, "fix the bug");
    assert_eq!(recs[0].provider, "claude");
    assert_eq!(recs[1].kind, Kind::Assistant);
    assert_eq!(recs[1].text, "done");
    assert!(log.read(8, 1, None).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_trailing_partial_line_is_dropped_on_the_next_open() {
    let root = tmp("crash");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("codex", "one")).unwrap();
    let path = log.path(1);
    std::fs::write(
        &path,
        format!(
            "{}{{\"seq\":2,\"partial",
            std::fs::read_to_string(&path).unwrap()
        ),
    )
    .unwrap();
    let recs = log.read(1, 1, None).unwrap();
    assert_eq!(recs.len(), 1, "{recs:?}");
    assert_eq!(recs[0].text, "one");
    assert_eq!(
        log.append(1, runlog::user_record("codex", "two")).unwrap(),
        2
    );
    let recs = log.read(1, 1, None).unwrap();
    assert_eq!(
        recs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        ["one", "two"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A read never writes the log: a record half written while the run appends is skipped, the file's bytes stay as they
/// are, and every whole record still comes back. Only the writer repairs the cut line (control: the next append).
#[test]
fn a_read_leaves_a_half_written_last_line_to_the_writer() {
    let root = tmp("half");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("codex", "one")).unwrap();
    log.append(1, runlog::user_record("codex", "two")).unwrap();
    let path = log.path(1);
    let mut bytes = std::fs::read(&path).unwrap();
    // Cut inside a two-byte character, as a write can be.
    bytes.extend_from_slice(b"{\"seq\":3,\"text\":\"caf\xc3");
    std::fs::write(&path, &bytes).unwrap();
    for reader in [&log, &RunLog::at(&root)] {
        let recs = reader.read(1, 1, None).unwrap();
        assert_eq!(
            recs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert_eq!(
            std::fs::read(&path).unwrap(),
            bytes,
            "the read wrote the log"
        );
    }
    assert_eq!(
        log.append(1, runlog::user_record("codex", "three"))
            .unwrap(),
        3,
        "control: the writer cuts the half line and goes on"
    );
    let recs = log.read(1, 1, None).unwrap();
    assert_eq!(
        recs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        ["one", "two", "three"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_large_tool_result_is_a_blob_and_reads_back_in_full() {
    let root = tmp("blob");
    let log = RunLog::open(&root).unwrap();
    let big = "x".repeat(BLOB_MIN);
    let ev = step(StepStatus::Done, "c1", Some(&big));
    log.append(3, runlog::from_event("claude", &ev).unwrap())
        .unwrap();
    let recs = log.read(3, 1, None).unwrap();
    assert_eq!(recs.len(), 1);
    assert!(
        recs[0].text.is_empty(),
        "inline text should have been spilled"
    );
    assert!(recs[0].blob.is_some());
    assert_eq!(recs[0].body(&root), big);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn secrets_are_redacted_before_they_are_written() {
    let root = tmp("redact");
    let log = RunLog::open(&root).unwrap();
    let raw = "token ghp_ABCDEFGHIJKLMNOPQRSTUVWX1234 leaked";
    log.append(4, runlog::user_record("claude", raw)).unwrap();
    let recs = log.read(4, 1, None).unwrap();
    assert_eq!(recs[0].text, redact(raw));
    assert!(recs[0].text.contains(REDACTED));
    assert!(!recs[0].text.contains("ghp_"));
    let file = std::fs::read_to_string(log.path(4)).unwrap();
    assert!(!file.contains("ghp_ABCDEFGHIJKLMNOPQRSTUVWX1234"), "{file}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn runner_events_land_in_the_log_tagged_with_the_provider() {
    let root = tmp("hook");
    runlog::sink_user(&root, 9, "claude", "fix the leak");
    runlog::sink_event(
        &root,
        9,
        "claude",
        &AgentEvent::Text {
            delta: "looking".into(),
            phase: None,
        },
    );
    runlog::sink_event(&root, 9, "claude", &step(StepStatus::Running, "t1", None));
    runlog::sink_event(
        &root,
        9,
        "claude",
        &step(StepStatus::Done, "t1", Some("full tool output here")),
    );
    runlog::sink_event(
        &root,
        9,
        "claude",
        &AgentEvent::Failover {
            from: "claude".into(),
            to: "codex".into(),
            note: "limit".into(),
        },
    );
    let recs = RunLog::at(&root).read(9, 1, None).unwrap();
    assert_eq!(
        recs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            Kind::User,
            Kind::Assistant,
            Kind::ToolCall,
            Kind::ToolResult,
            Kind::ProviderSwitch
        ]
    );
    assert_eq!(recs[0].provider, "claude");
    assert_eq!(recs[1].provider, "claude");
    assert_eq!(recs[2].provider, "claude");
    assert_eq!(recs[2].id, "t1");
    assert_eq!(recs[3].text, "full tool output here");
    assert_eq!(recs[3].id, "t1");
    assert_eq!(recs[4].from.as_deref(), Some("claude"));
    assert_eq!(recs[4].to.as_deref(), Some("codex"));
    assert_eq!(recs[4].provider, "codex");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_store_persist_sites_write_the_same_kinds() {
    let root = tmp("store");
    let store = sequence_core::Store::open(root.join("sequence.db")).unwrap();
    let th = store.create_thread("t", "claude", None).unwrap();
    store
        .add_message(th, "user", "text", "fix the leak")
        .unwrap();
    store
        .record_event(
            th,
            "claude",
            "d0",
            &AgentEvent::Text {
                delta: "looking".into(),
                phase: None,
            },
        )
        .unwrap();
    store
        .record_event(th, "claude", "d0", &step(StepStatus::Running, "t1", None))
        .unwrap();
    store
        .record_event(
            th,
            "claude",
            "d0",
            &step(StepStatus::Done, "t1", Some("full tool output here")),
        )
        .unwrap();
    let recs = RunLog::at(root.join("runlogs")).read(th, 1, None).unwrap();
    assert_eq!(
        recs.iter().map(|r| r.kind).collect::<Vec<_>>(),
        [
            Kind::User,
            Kind::Assistant,
            Kind::ToolCall,
            Kind::ToolResult
        ]
    );
    assert!(recs.iter().all(|r| r.provider == "claude"), "{recs:?}");
    assert_eq!(recs[3].text, "full tool output here");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn search_and_read_cover_scope_kinds_and_an_infix_fallback() {
    let root = tmp("search");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("claude", "deploy the api"))
        .unwrap();
    log.append(
        1,
        runlog::from_event(
            "claude",
            &AgentEvent::Text {
                delta: "run pnpm-test-onboarding daily".into(),
                phase: None,
            },
        )
        .unwrap(),
    )
    .unwrap();
    log.append(2, runlog::user_record("codex", "unrelated zebra"))
        .unwrap();
    let hits = log.search("deploy", None, &[], 10).unwrap();
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].thread_id, 1);
    assert_eq!(hits[0].kind, Kind::User);
    let scoped = log.search("deploy", Some(2), &[], 10).unwrap();
    assert!(scoped.is_empty(), "{scoped:?}");
    let kinds = log
        .search("onboarding", None, &[Kind::Assistant], 10)
        .unwrap();
    assert_eq!(kinds.len(), 1);
    assert_eq!(kinds[0].kind, Kind::Assistant);
    let infix = log.search("test-onb", None, &[], 10).unwrap();
    assert_eq!(
        infix.len(),
        1,
        "scan fallback should find the infix: {infix:?}"
    );
    let slice = log.read(1, 2, Some(2)).unwrap();
    assert_eq!(slice.len(), 1);
    assert_eq!(slice[0].kind, Kind::Assistant);
    let _ = std::fs::remove_dir_all(&root);
}

/// A step a run stored says which run it belongs to in the run log; one stored with no run (synced, imported) says none.
#[test]
fn a_runs_step_line_names_its_run() {
    let root = tmp("step-run");
    let s = sequence_core::Store::memory_db()
        .unwrap()
        .with_runlog(&root);
    let t = s.create_thread("t", "claude", None).unwrap();
    s.record_run_event_id(
        "r-1",
        t,
        "claude",
        "d1",
        &step(StepStatus::Failed, "a", None),
    )
    .unwrap();
    s.record_event(t, "claude", "d1", &step(StepStatus::Failed, "b", None))
        .unwrap();
    let recs = RunLog::at(&root).read(t, 1, None).unwrap();
    let runs: Vec<_> = recs
        .iter()
        .filter(|r| r.kind == Kind::ToolResult)
        .map(|r| (r.id.as_str(), r.run.as_deref()))
        .collect();
    assert_eq!(runs, [("a", Some("r-1")), ("b", None)]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_context_full_error_writes_a_switch_and_the_next_prompt_retrieves() {
    let root = tmp("context-full");
    let s = sequence_core::Store::memory_db()
        .unwrap()
        .with_runlog(&root);
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "first ask").unwrap();
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Error {
            message: "Context limit reached".into(),
        },
    )
    .unwrap();
    let (from, why) = runlog::last_continue(&root, t).expect("a switch");
    assert_eq!(from, "claude");
    assert_eq!(why, runlog::ContinueWhy::Context);
    assert_eq!(
        s.prepare_continue(t, "claude", "sonnet"),
        Some(("claude".into(), runlog::ContinueWhy::Context))
    );
    let hist = s.text_messages(t, 40).unwrap();
    let p = sequence_core::context::pack_continue_at(
        &[],
        &hist,
        "keep going",
        &from,
        why,
        24_000,
        Some("runlogs/1.jsonl"),
    );
    assert!(
        p.prompt.contains("filled its context window"),
        "{}",
        p.prompt
    );
    assert!(p.prompt.contains("runlogs/1.jsonl"), "{}", p.prompt);
    assert!(!p.prompt.contains("usage limit"), "{}", p.prompt);
    let digest = s.compact_history(t, "keep going", 24_000).unwrap();
    assert!(!p.prompt.contains(&digest) || digest.is_empty() || p.prompt.contains("<continue>"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_model_change_writes_a_switch_and_the_next_prompt_retrieves() {
    let root = tmp("model-switch");
    let s = sequence_core::Store::memory_db()
        .unwrap()
        .with_runlog(&root);
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "first ask").unwrap();
    assert!(s.prepare_continue(t, "claude", "sonnet").is_none());
    let why = s
        .prepare_continue(t, "claude", "opus")
        .expect("model switch");
    assert_eq!(why.1, runlog::ContinueWhy::Model);
    assert_eq!(why.0, "claude");
    let recs = RunLog::at(&root).read(t, 1, None).unwrap();
    assert!(
        recs.iter()
            .any(|r| r.kind == Kind::ProviderSwitch && r.name == "model"),
        "{recs:?}"
    );
    let a = runlog::continue_note_for("claude", runlog::ContinueWhy::Model, Some("/l.jsonl"));
    let b = runlog::continue_note_for("claude", runlog::ContinueWhy::Model, Some("/l.jsonl"));
    assert_eq!(a, b);
    assert!(a.contains("The model changed"), "{a}");
    // A "hello" after a model switch must not make Codex tail the run log first. The note points at
    // the log only for a request that needs earlier detail.
    assert!(a.contains("/l.jsonl"), "{a}");
    assert!(!a.contains("before asking"), "{a}");
    assert!(
        a.contains("only when the request needs earlier detail"),
        "{a}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_miss_on_a_healthy_index_never_reads_the_jsonl() {
    let root = tmp("miss");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("claude", "deploy the api"))
        .unwrap();
    // A directory in place of the thread file makes any scan fail.
    std::fs::remove_file(log.path(1)).unwrap();
    std::fs::create_dir(log.path(1)).unwrap();
    let hits = log.search("zebra", Some(1), &[], 10).unwrap();
    assert!(hits.is_empty(), "{hits:?}");
    assert_eq!(log.search("deploy", Some(1), &[], 10).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_missing_or_corrupt_index_falls_back_to_the_scan() {
    let root = tmp("fallback");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("claude", "deploy the api"))
        .unwrap();
    std::fs::write(root.join("index.db"), b"not a database at all").unwrap();
    assert_eq!(log.search("deploy", Some(1), &[], 10).unwrap().len(), 1);
    std::fs::remove_file(root.join("index.db")).unwrap();
    assert_eq!(log.search("deploy", Some(1), &[], 10).unwrap().len(), 1);
    assert!(
        !root.join("index.db").exists(),
        "a search must not create the index"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rebuild_index_restores_all_threads_and_blob_bodies() {
    let root = tmp("rebuild-all");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("claude", "orchid"))
        .unwrap();
    let body = format!("{} zephyr", "x".repeat(BLOB_MIN));
    log.append(
        2,
        runlog::from_event("codex", &step(StepStatus::Done, "c1", Some(&body))).unwrap(),
    )
    .unwrap();
    std::fs::remove_file(root.join("index.db")).unwrap();
    log.rebuild_index().unwrap();
    for id in [1, 2] {
        std::fs::remove_file(log.path(id)).unwrap();
        std::fs::create_dir(log.path(id)).unwrap();
    }
    assert_eq!(log.search("orchid", None, &[], 10).unwrap()[0].thread_id, 1);
    assert_eq!(log.search("zephyr", None, &[], 10).unwrap()[0].thread_id, 2);
    assert_eq!(
        log.search("bash", Some(2), &[Kind::ToolResult], 10)
            .unwrap()
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rebuild_index_replaces_corrupt_and_partial_indexes_without_duplicates() {
    let root = tmp("rebuild-replace");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("claude", "orchid"))
        .unwrap();
    log.append(2, runlog::user_record("codex", "orchid"))
        .unwrap();
    let sources = [
        std::fs::read(log.path(1)).unwrap(),
        std::fs::read(log.path(2)).unwrap(),
    ];
    std::fs::write(root.join("index.db"), b"corrupt").unwrap();
    log.rebuild_index().unwrap();
    let db = rusqlite::Connection::open(root.join("index.db")).unwrap();
    db.execute("DELETE FROM fts WHERE thread = 2", []).unwrap();
    drop(db);
    log.rebuild_index().unwrap();
    log.rebuild_index().unwrap();
    let hits = log.search("orchid", None, &[], 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits.iter().filter(|h| h.thread_id == 1).count(), 1);
    assert_eq!(hits.iter().filter(|h| h.thread_id == 2).count(), 1);
    assert_eq!(std::fs::read(log.path(1)).unwrap(), sources[0]);
    assert_eq!(std::fs::read(log.path(2)).unwrap(), sources[1]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn rebuild_index_reports_failure_without_replacing_existing_index() {
    let root = tmp("rebuild-failure");
    let log = RunLog::open(&root).unwrap();
    log.append(1, runlog::user_record("claude", "orchid"))
        .unwrap();
    let index = std::fs::read(root.join("index.db")).unwrap();
    std::fs::create_dir(log.path(2)).unwrap();
    assert!(log.rebuild_index().is_err());
    assert_eq!(std::fs::read(root.join("index.db")).unwrap(), index);
    assert_eq!(log.search("orchid", Some(1), &[], 10).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn read_page_caps_records_and_bytes_and_paging_reaches_the_end() {
    let root = tmp("page");
    let log = RunLog::open(&root).unwrap();
    for i in 1..=200 {
        let text = if i == 120 {
            "x".repeat(100 * 1024)
        } else {
            format!("line {i}")
        };
        log.append(1, runlog::user_record("claude", &text)).unwrap();
    }
    let mut from = 1;
    let mut seen = Vec::new();
    let mut pages = 0;
    loop {
        let page = log.read_page(1, from, None).unwrap();
        let bytes: usize = page.records.iter().map(|r| r.text.len()).sum();
        assert!(page.records.len() <= runlog::PAGE_RECORDS, "{from}");
        assert!(bytes <= runlog::PAGE_BYTES + 64, "{bytes} at {from}");
        seen.extend(page.records.iter().map(|r| r.seq));
        pages += 1;
        match page.next_from {
            Some(n) => {
                assert!(n > from, "paging must advance");
                from = n;
            }
            None => break,
        }
    }
    assert_eq!(seen, (1..=200).collect::<Vec<u64>>());
    assert!(pages >= 4);
    let big = log.read_page(1, 120, Some(120)).unwrap();
    assert!(big.records[0].text.contains("truncated, read seq 120"));
    assert_eq!(big.next_from, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn continue_benchmark_covers_ten_long_sessions() {
    let rows = continue_benchmark::run();
    assert_eq!(rows.len(), 10);
    let turns: Vec<_> = rows.iter().map(|row| row.turns).collect();
    assert!(turns.iter().all(|turns| *turns >= 100));
    assert!(turns.iter().min() < turns.iter().max());
    assert!(rows
        .iter()
        .all(|row| row.regular.is_some() && row.retrieval.is_some()));
}

#[test]
fn continue_benchmark_recovers_old_error_without_summary_call() {
    let rows = continue_benchmark::run();
    let result = &rows[0];
    assert!(result.old_error_hit);
    assert!(result.old_error_retrieved.contains("ERR_BENCH_7F3A"));
    assert!(!result.retrieval_prompt.contains("summar"));
}

#[test]
fn continue_benchmark_report_contains_measured_metrics() {
    let report = continue_benchmark::report(continue_benchmark::run());
    println!("{report}");
    assert!(report.contains("Regular context packing"));
    assert!(report.contains("Continue by retrieval"));
    for field in ["prompt_bytes", "token_estimate", "elapsed_us"] {
        assert!(report.contains(field), "missing {field}");
    }
    for session in 0..10 {
        for path in ["Regular context packing", "Continue by retrieval"] {
            assert!(report.contains(&format!("| session-{session} | ")));
            assert!(report.contains(&format!("| {path} |")));
        }
    }
    assert_eq!(report.lines().count(), 22);
}

mod continue_benchmark {
    use super::*;
    use sequence_core::context::{self, estimate_tokens};
    use sequence_core::runlog::ContinueWhy;
    use std::sync::OnceLock;
    use std::time::Instant;

    pub struct PathMetrics {
        pub prompt_bytes: usize,
        pub token_estimate: usize,
        pub elapsed_us: u128,
    }

    pub struct Row {
        pub name: String,
        pub turns: usize,
        pub regular: Option<PathMetrics>,
        pub retrieval: Option<PathMetrics>,
        pub retrieval_prompt: String,
        pub old_error_hit: bool,
        pub old_error_retrieved: String,
    }

    pub fn run() -> &'static [Row] {
        static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
        ROWS.get_or_init(|| {
            let root = tmp("continue-bench");
            let log = RunLog::open(&root).unwrap();
            let mut rows = Vec::new();
            for session in 0..10 {
                let turns = 100 + session * 13;
                let thread_id = 10_000 + session as i64;
                let mut history = Vec::with_capacity(turns * 2);
                for turn in 0..turns {
                    let error = session == 0 && turn == turns / 3;
                    let user = format!("session {session} turn {turn}: inspect component and preserve the existing behavior");
                    let assistant = if error {
                        "Known old failure: ERR_BENCH_7F3A database cursor closed before commit".to_string()
                    } else {
                        format!("session {session} turn {turn}: reviewed the implementation and recorded the result. {}", "context detail ".repeat(4 + turn % 7))
                    };
                    log.append(thread_id, runlog::user_record("fixture", &user)).unwrap();
                    log.append(
                        thread_id,
                        runlog::from_event(
                            "fixture",
                            &AgentEvent::Text {
                                delta: assistant.clone(), phase: None },
                        )
                        .unwrap(),
                    )
                    .unwrap();
                    history.push(message(thread_id, "user", user, (turn * 2) as i64));
                    history.push(message(thread_id, "agent", assistant, (turn * 2 + 1) as i64));
                }

                let request = "Continue the work. Retrieve any older turn needed to diagnose a failure.";
                let started = Instant::now();
                let regular = context::pack(&[], &history, request, 24_000);
                let regular_elapsed = started.elapsed().as_micros();

                let started = Instant::now();
                let hits = log
                    .search("ERR_BENCH_7F3A", Some(thread_id), &[Kind::Assistant], 5)
                    .unwrap();
                let old_error_hit = !hits.is_empty();
                let old_error_retrieved = if session == 0 {
                    let hit = hits.first().expect("old fixture error is searchable");
                    log.read(thread_id, hit.seq, Some(hit.seq)).unwrap()[0]
                        .text
                        .clone()
                } else {
                    String::new()
                };
                let tail_start = history.len().saturating_sub(24);
                let retrieval = context::pack_continue_at(
                    &[],
                    &history[tail_start..],
                    request,
                    "fixture",
                    ContinueWhy::Context,
                    24_000,
                    Some(&log.path(thread_id).display().to_string()),
                );
                let retrieval_elapsed = started.elapsed().as_micros();
                rows.push(Row {
                    name: format!("session-{session}"),
                    turns,
                    regular: Some(metrics(regular.prompt, regular_elapsed)),
                    retrieval_prompt: retrieval.prompt.clone(),
                    retrieval: Some(metrics(retrieval.prompt, retrieval_elapsed)),
                    old_error_hit,
                    old_error_retrieved,
                });
            }
            let _ = std::fs::remove_dir_all(root);
            rows
        })
    }

    fn message(thread_id: i64, role: &str, body: String, id: i64) -> Message {
        Message {
            id,
            thread_id,
            role: role.into(),
            kind: "text".into(),
            body,
            created_at: 0,
            run_id: None,
        }
    }

    fn metrics(prompt: String, elapsed_us: u128) -> PathMetrics {
        PathMetrics {
            prompt_bytes: prompt.len(),
            token_estimate: estimate_tokens(&prompt),
            elapsed_us,
        }
    }

    pub fn report(rows: &[Row]) -> String {
        let mut out = String::from("| session | turns | path | prompt_bytes | token_estimate | elapsed_us |\n|---|---:|---|---:|---:|---:|\n");
        for row in rows {
            for (label, metrics) in [
                ("Regular context packing", row.regular.as_ref()),
                ("Continue by retrieval", row.retrieval.as_ref()),
            ] {
                let m = metrics.expect("benchmark path has metrics");
                out.push_str(&format!(
                    "| {} | {} | {} | {} | {} | {} |\n",
                    row.name, row.turns, label, m.prompt_bytes, m.token_estimate, m.elapsed_us
                ));
            }
        }
        out
    }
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

/// A thread made on Claude whose turn runs on Codex (a Pilot, or a switched thread): every line of that turn names
/// Codex. The live pump writes runs of text deltas in one batch, and the person's own line is written by the store;
/// both used to take the thread's stored agent, so one Codex reply alternated `claude` and `codex` line by line.
#[test]
fn a_turn_on_another_agent_logs_every_line_under_the_agent_that_ran_it() {
    let root = tmp("turn-agent");
    let s = sequence_core::Store::memory_db()
        .unwrap()
        .with_runlog(&root);
    let t = s.create_thread("t", "claude", None).unwrap();
    // Before any turn the thread's own agent names the person's line.
    s.add_message(t, "user", "text", "hi").unwrap();
    s.prepare_continue(t, "codex", "gpt-5.5");
    s.add_message(t, "user", "text", "hello").unwrap();
    s.add_run_text_events_as("r", t, "codex", &["I'll".into(), " check".into()])
        .unwrap();
    s.add_text_events_as(t, "codex", &["Hello".into(), "!".into()])
        .unwrap();
    s.record_run_event_id(
        "r",
        t,
        "codex",
        "d0",
        &AgentEvent::Text {
            delta: " done".into(),
            phase: None,
        },
    )
    .unwrap();
    let got: Vec<(String, String)> = RunLog::open(&root)
        .unwrap()
        .read(t, 0, None)
        .unwrap()
        .into_iter()
        .filter(|r| matches!(r.kind, Kind::User | Kind::Assistant))
        .map(|r| (r.text, r.provider))
        .collect();
    let want = |text: &str, p: &str| (text.to_string(), p.to_string());
    assert_eq!(
        got,
        vec![
            want("hi", "claude"),
            want("hello", "codex"),
            want("I'll check", "codex"),
            want("Hello!", "codex"),
            want(" done", "codex"),
        ]
    );
}
