//! Nova's own calls to a connector's tools: one session starts the server, says hello once, calls tools in turn and
//! reads each answer's payload; a tool's failure is an error, and the session ends the server.
use sequence_core::connectors::StdioSession;
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

fn gmail() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/gmail.mjs")
        .to_string_lossy()
        .into_owned()
}

fn node() -> String {
    std::env::var("NODE").unwrap_or_else(|_| "node".into())
}

const WAIT: Duration = Duration::from_secs(20);

#[tokio::test]
async fn a_session_calls_tools_in_turn_and_reads_their_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let rec = dir.path().join("record.jsonl");
    let args = vec![
        gmail(),
        "--record".into(),
        rec.to_string_lossy().into_owned(),
    ];
    let mut s = StdioSession::start(&node(), &args, &[], WAIT)
        .await
        .expect("the server starts");
    let found = s
        .call("search_threads", json!({"query": "label:Clients"}), WAIT)
        .await
        .unwrap();
    let ids: Vec<&str> = found["threads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["t-101", "t-102", "t-103", "t-106"]);
    let thread = s
        .call("get_thread", json!({"threadId": "t-101"}), WAIT)
        .await
        .unwrap();
    assert_eq!(
        thread["messages"][0]["subject"],
        "Launch date for the spring site"
    );
    let missing = s
        .call("get_thread", json!({"threadId": "t-999"}), WAIT)
        .await
        .unwrap_err();
    assert!(
        missing.contains("No thread t-999"),
        "a tool's failure is an error: {missing}"
    );
    s.close().await;
    let lines: Vec<serde_json::Value> = std::fs::read_to_string(&rec)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let methods: Vec<&str> = lines
        .iter()
        .map(|l| l["method"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        ["initialize", "tools/call", "tools/call", "tools/call"],
        "one hello, then the calls"
    );
}

#[tokio::test]
async fn a_server_that_never_answers_fails_in_time() {
    let args = vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-mcp/server.mjs")
            .to_string_lossy()
            .into_owned(),
        "--silent".into(),
    ];
    let started = std::time::Instant::now();
    let err = StdioSession::start(&node(), &args, &[], Duration::from_secs(2))
        .await
        .err()
        .expect("no answer, no session");
    assert!(err.contains("did not answer"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(10));
}
