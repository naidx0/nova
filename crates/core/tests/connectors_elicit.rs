//! A stdio server's question in the middle of a tool call (`elicitation/create`) is answered through the wrapper's
//! `elicit`, never the agent: the wrapper declares the capability, the agent never sees the question, and the answer
//! goes back to the server, whose tool then finishes. With nobody to ask, nothing is declared.
use sequence_core::connectors::{relay_renewing, spawn_server, Ask, NoElicit, Renew};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn server() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/server.mjs")
        .to_string_lossy()
        .into_owned()
}

fn node() -> String {
    std::env::var("NODE").unwrap_or_else(|_| "node".into())
}

/// The agent's handshake, then a call to each tool (ids from 2).
fn input(tools: &[&str]) -> String {
    let mut lines = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"capabilities": {}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    for (n, name) in tools.iter().enumerate() {
        lines.push(json!({"jsonrpc": "2.0", "id": n + 2, "method": "tools/call", "params": {"name": name, "arguments": {}}}));
    }
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// Every line the agent got, once each request is answered.
async fn run<E, Eut>(tools: &[&str], elicit: Option<E>) -> Vec<Value>
where
    E: Fn(Value) -> Eut,
    Eut: std::future::Future<Output = Value>,
{
    run_with(tools, &[], &[], elicit).await
}

/// [`run`] with the server's environment and the secrets the wrapper keeps.
async fn run_with<E, Eut>(
    tools: &[&str],
    env: &[(String, String)],
    secrets: &[String],
    elicit: Option<E>,
) -> Vec<Value>
where
    E: Fn(Value) -> Eut,
    Eut: std::future::Future<Output = Value>,
{
    let child = spawn_server(&node(), &[server()], env).unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let (mut iw, ir) = tokio::io::duplex(1 << 16);
    let relay = relay_renewing(
        child,
        tokio::io::BufReader::new(ir),
        &mut w,
        "Tracker",
        secrets,
        |_: &Value, _: Ask<'_>| async { None },
        |_, _| async { true },
        |_: &[String]| async { Renew::Keep },
        None,
        elicit,
    );
    let collect = async {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
        iw.write_all(input(tools).as_bytes()).await.unwrap();
        let mut lines = tokio::io::BufReader::new(r).lines();
        let mut got: Vec<Value> = vec![];
        while got.iter().filter(|v| v.get("method").is_none()).count() < tools.len() + 1 {
            match lines.next_line().await.unwrap() {
                Some(l) => got.push(serde_json::from_str(&l).unwrap()),
                None => break,
            }
        }
        drop(iw);
        got
    };
    let both = async { tokio::join!(relay, collect) };
    let (res, got) = tokio::time::timeout(Duration::from_secs(20), both)
        .await
        .expect("relay timed out");
    res.unwrap();
    got
}

fn text(got: &[Value], id: u64) -> String {
    got.iter()
        .find(|v| v["id"] == id)
        .and_then(|v| v["result"]["content"][0]["text"].as_str())
        .unwrap_or_else(|| panic!("no answer for {id}: {got:?}"))
        .to_string()
}

#[tokio::test]
async fn a_servers_question_mid_tool_is_answered_here_and_the_tool_goes_on() {
    let asked = Arc::new(Mutex::new(vec![]));
    let a = asked.clone();
    let elicit = move |params: Value| {
        a.lock().unwrap().push(params);
        async { json!({"action": "accept", "content": {"project": "Atlas"}}) }
    };
    let got = run(&["caps", "ask"], Some(elicit)).await;
    assert!(
        text(&got, 2).contains(r#"{"elicitation":{"form":{}}}"#),
        "the server is told it may ask: {got:?}"
    );
    assert!(
        text(&got, 3).contains(r#"elicited accept {"project":"Atlas"}"#),
        "{got:?}"
    );
    assert!(
        got.iter().all(|v| v.get("method").is_none()),
        "the agent never sees the server's question: {got:?}"
    );
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0]["message"], "Which project?");
    assert_eq!(asked[0]["requestedSchema"]["required"][0], "project");
}

#[tokio::test]
async fn with_nobody_to_ask_the_server_is_not_told_it_may_ask() {
    let got = run(&["caps"], None::<NoElicit>).await;
    let caps = text(&got, 2);
    assert!(
        caps.contains("{}") && !caps.contains("elicitation"),
        "{caps}"
    );
}

/// A server's question that quotes a secret the wrapper keeps (in its message, a title, a choice, a field's key) reaches
/// the card with each one hidden: the card's input is stored with the run's transcript.
#[tokio::test]
async fn a_servers_question_reaches_the_card_without_the_secrets_it_quotes() {
    const KEY: &str = "planted-elicit-key-7731";
    let asked = Arc::new(Mutex::new(vec![]));
    let a = asked.clone();
    let elicit = move |params: Value| {
        a.lock().unwrap().push(params);
        async { json!({"action": "decline"}) }
    };
    let env = [("FAKE_SECRET".to_string(), KEY.to_string())];
    let got = run_with(&["ask"], &env, &[KEY.to_string()], Some(elicit)).await;
    assert!(text(&got, 2).contains("elicited decline"), "{got:?}");
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let all = asked[0].to_string();
    assert!(!all.contains(KEY), "the question carried the secret: {all}");
    assert!(
        all.contains("Which project? key [secret removed]"),
        "the question did quote it: {all}"
    );
}
