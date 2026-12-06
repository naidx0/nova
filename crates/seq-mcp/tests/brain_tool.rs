//! `query_user_brain`: the person's past words on a choice, read-only (docs/research/RESEARCH-personal-brain.md). Listed
//! only where the host says the run is the person's own seat and it has their imported history (`Caps::brain`), and
//! only to the lead. Anywhere else the call is answered `not_known` with no quote, in code, before the host: a peer
//! learns nothing, not even whether there is a history to read.
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// A host whose seat a test sets and changes between calls (a warm session's next turn can be a peer's), and that
/// records every `query_user_brain` call that reaches it.
struct Host {
    caps: Caps,
    own_seat: AtomicBool,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Host {
    fn new(caps: Caps) -> (Arc<Self>, Arc<Mutex<Vec<String>>>) {
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        (
            Arc::new(Host {
                caps,
                own_seat: AtomicBool::new(caps.brain),
                seen: seen.clone(),
            }),
            seen,
        )
    }
}

#[async_trait::async_trait]
impl Harness for Host {
    async fn caps(&self, _: &Caller) -> Caps {
        Caps {
            brain: self.own_seat.load(Ordering::SeqCst),
            ..self.caps
        }
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Deny
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Err(HarnessError::Failed("no".into()))
    }
    async fn await_task(&self, _: &Caller, t: &str, _: u64) -> Result<TaskResult, HarnessError> {
        Err(HarnessError::UnknownTask(t.into()))
    }
    async fn memory_read(
        &self,
        _: &Caller,
        _: &str,
        _: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        Ok(vec![])
    }
    async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
        Ok(())
    }
    async fn query_user_brain(&self, _: &Caller, a: &BrainArgs) -> Result<Value, HarnessError> {
        self.seen.lock().unwrap().push(a.question.clone());
        Ok(json!({
            "status": "answered", "confidence": "high", "note": "n",
            "quotes": [{"text": "Use a red outline.", "author": "human", "source": "claude_code", "path": "p.jsonl",
                        "session": "s", "line": 3, "date": "2026-10-01", "project": "c:/work", "score": 1.0}]
        }))
    }
}

async fn client(
    h: Arc<dyn Harness>,
    depth: u32,
) -> rmcp::service::RunningService<rmcp::RoleClient, C> {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        h,
        Caller {
            run_id: format!("brain-run-d{depth}"),
            depth,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

async fn tools(c: &rmcp::service::RunningService<rmcp::RoleClient, C>) -> Vec<rmcp::model::Tool> {
    c.list_all_tools().await.unwrap()
}

async fn names(c: &rmcp::service::RunningService<rmcp::RoleClient, C>) -> Vec<String> {
    tools(c)
        .await
        .into_iter()
        .map(|t| t.name.to_string())
        .collect()
}

async fn call(
    c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
    args: Value,
) -> (bool, String) {
    let r = c
        .call_tool(
            CallToolRequestParams::new("query_user_brain")
                .with_arguments(args.as_object().unwrap().clone()),
        )
        .await
        .unwrap();
    let text = r
        .content
        .first()
        .and_then(|c| c.as_text())
        .map(|t| t.text.clone())
        .unwrap_or_default();
    (r.is_error != Some(true), text)
}

fn seat(brain: bool) -> Caps {
    Caps {
        brain,
        ..Caps::default()
    }
}

fn ask() -> Value {
    json!({ "question": "button style for destructive actions", "keywords": ["destructive", "danger", "red", "outline"] })
}

#[tokio::test]
async fn the_lead_in_the_persons_own_seat_lists_query_user_brain_and_no_one_else_does() {
    let (own, _) = Host::new(seat(true));
    let c = client(own.clone(), 0).await;
    let listed = tools(&c).await;
    let t = listed
        .iter()
        .find(|t| t.name == "query_user_brain")
        .expect("the lead in the person's own seat lists query_user_brain");
    let desc = t.description.clone().unwrap_or_default().to_string();
    assert!(desc.len() <= 600, "{} bytes: {desc}", desc.len());
    for word in [
        "question",
        "keywords",
        "not_known",
        "owner_only",
        "never permission",
        "act if reversible",
    ] {
        assert!(desc.contains(word), "{word} missing from {desc:?}");
    }
    let schema = serde_json::to_value(&*t.input_schema).unwrap();
    assert_eq!(schema["required"], json!(["question"]), "{schema}");
    // Not a sub-agent, not a run the host does not call the person's own seat, not a teammate's direct message.
    assert!(!names(&client(own, 1).await)
        .await
        .contains(&"query_user_brain".to_string()));
    let (peer, _) = Host::new(seat(false));
    assert!(!names(&client(peer, 0).await)
        .await
        .contains(&"query_user_brain".to_string()));
    let (dm, _) = Host::new(Caps {
        dm: true,
        brain: true,
        ..Caps::default()
    });
    assert_eq!(
        names(&client(dm, 0).await).await,
        ["await", "delegate", "workspace"]
    );
    assert!(lists("query_user_brain", 0, DEFAULT_MAX_DEPTH, seat(true)));
    assert!(!lists(
        "query_user_brain",
        0,
        DEFAULT_MAX_DEPTH,
        seat(false)
    ));
    assert!(!lists("query_user_brain", 1, DEFAULT_MAX_DEPTH, seat(true)));
}

/// The seat is asked at every call. A peer's turn in a warm session that listed the tool, and a sub-agent that calls it
/// unlisted, get `not_known` with no quote and never reach the host; the same lead back in the person's seat (the
/// control) gets the host's answer.
#[tokio::test]
async fn a_peer_gets_not_known_with_no_quote_and_the_owner_gets_the_answer() {
    let (h, seen) = Host::new(seat(true));
    let c = client(h.clone(), 0).await;
    let (ok, text) = call(&c, ask()).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "answered");
    assert_eq!(v["quotes"].as_array().unwrap().len(), 1);
    h.own_seat.store(false, Ordering::SeqCst);
    let (ok, text) = call(&c, ask()).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "not_known", "{text}");
    assert_eq!(v["quotes"].as_array().map(Vec::len), Some(0), "{text}");
    h.own_seat.store(true, Ordering::SeqCst);
    let child = client(h.clone(), 1).await;
    let (_, text) = call(&child, ask()).await;
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["quotes"].as_array().map(Vec::len)),
        (Some("not_known"), Some(0))
    );
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "only the owner's call reached the host"
    );
    // An empty question is refused before the host.
    let (ok, text) = call(&c, json!({ "question": "  " })).await;
    assert!(!ok && text.contains("question"), "{text}");
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn query_user_brain_crosses_the_socket() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-brain-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let (h, seen) = Host::new(seat(true));
    let host: Arc<dyn Harness> = h;
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, host).await });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let c = client(Arc::new(SocketHarness { path }), 0).await;
    assert!(names(&c).await.contains(&"query_user_brain".to_string()));
    let (ok, text) = call(&c, ask()).await;
    assert!(ok, "{text}");
    assert!(text.contains("red outline"), "{text}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The local harness (`seqd`) answers from a real `brain.db`, imported from the core eval's synthetic tree, for the
/// calling thread's project. Off until a brain is given.
#[tokio::test]
async fn the_local_harness_answers_from_a_real_brain_for_the_threads_project() {
    use futures::FutureExt;
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-brain-local-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let db = dir.join("brain.db");
    {
        let mut b = sequence_core::brain::BrainStore::open(&db).unwrap();
        let projects = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../core/tests/fixtures/brain/claude/projects");
        let r = sequence_core::brain::import(&mut b, &projects).unwrap();
        assert!(r.chunks_added > 40, "{r:?}");
    }
    let store = sequence_core::Store::memory_db().unwrap();
    let here = store
        .create_thread_as("Alpha", "claude", None, "chat", Some(r"C:\work\alpha"))
        .unwrap();
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Deny }.boxed());
    let spawner: Spawner = Arc::new(|_a: Spawn| {
        async { Err::<Box<dyn seq_providers::Session>, String>("no sessions".into()) }.boxed()
    });
    let local = LocalHarness::new(store, approver, spawner, DEFAULT_MAX_DEPTH);
    local.bind_run("brain-run-d0", here);
    let c = client(Arc::new(local.clone()), 0).await;
    assert!(
        !names(&c).await.contains(&"query_user_brain".to_string()),
        "off by default"
    );
    local.serve_brain(db.clone());
    let c = client(Arc::new(local), 0).await;
    assert!(names(&c).await.contains(&"query_user_brain".to_string()));
    let (ok, text) = call(&c, ask()).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "answered", "{text}");
    let q = &v["quotes"][0];
    assert_eq!(q["author"], "human", "{text}");
    assert!(
        q["text"].as_str().unwrap().contains("red outline button"),
        "{text}"
    );
    assert_eq!(q["path"], "projects/C--work-alpha/s-alpha-1.jsonl");
    assert_eq!(
        (q["line"].as_i64(), q["date"].as_str()),
        (Some(2), Some("2026-10-01"))
    );
    assert!(text.len() <= sequence_core::brain::query::REPLY_MAX);
    // The other project's words are not this thread's.
    let (_, text) = call(
        &c,
        json!({ "question": "beta dashboard accent", "keywords": ["teal", "accent", "rounded", "corners"] }),
    )
    .await;
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "not_known", "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
