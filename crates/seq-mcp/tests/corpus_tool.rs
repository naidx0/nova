//! `corpus`: the team's imported documents, transcripts and channel exports, read-only. Listed only where the host
//! says the run is the person's own seat and it keeps a corpus (`Caps::corpus`), and only to the lead. Anywhere else
//! the call is answered `unavailable`, in code, before the host: a peer learns nothing, not even whether a corpus
//! exists.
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
/// records every `corpus` call that reaches it.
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
                own_seat: AtomicBool::new(caps.corpus),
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
            corpus: self.own_seat.load(Ordering::SeqCst),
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
    async fn corpus(&self, _: &Caller, a: &CorpusArgs) -> Result<Value, HarnessError> {
        self.seen.lock().unwrap().push(a.action.clone());
        Ok(json!({
            "status": "answered", "semantic": false, "left_out": 0,
            "hits": [{"doc_id": 7, "source": "wiki", "title": "Refund policy", "author": "", "ts": 0,
                      "url": "", "summary": "Refunds in five days.", "text": "Refunds are paid within five days.",
                      "why": "words"}]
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
            run_id: format!("corpus-run-d{depth}"),
            depth,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

async fn names(c: &rmcp::service::RunningService<rmcp::RoleClient, C>) -> Vec<String> {
    c.list_all_tools()
        .await
        .unwrap()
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
            CallToolRequestParams::new("corpus").with_arguments(args.as_object().unwrap().clone()),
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

fn seat(corpus: bool) -> Caps {
    Caps {
        corpus,
        ..Caps::default()
    }
}

fn search() -> Value {
    json!({ "action": "search", "query": "refund window" })
}

#[tokio::test]
async fn the_lead_in_the_persons_own_seat_lists_corpus_and_no_one_else_does() {
    let (own, _) = Host::new(seat(true));
    let c = client(own.clone(), 0).await;
    let listed = c.list_all_tools().await.unwrap();
    let t = listed
        .iter()
        .find(|t| t.name == "corpus")
        .expect("the lead in the person's own seat lists corpus");
    let desc = t.description.clone().unwrap_or_default().to_string();
    assert!(desc.len() <= 600, "{} bytes: {desc}", desc.len());
    for word in ["search", "read", "doc_id", "source"] {
        assert!(desc.contains(word), "{word} missing from {desc:?}");
    }
    let schema = serde_json::to_value(&*t.input_schema).unwrap();
    assert_eq!(schema["required"], json!(["action"]), "{schema}");
    // Not a sub-agent, not a run the host does not call the person's own seat, not a teammate's direct message.
    assert!(!names(&client(own, 1).await)
        .await
        .contains(&"corpus".to_string()));
    let (peer, _) = Host::new(seat(false));
    assert!(!names(&client(peer, 0).await)
        .await
        .contains(&"corpus".to_string()));
    let (dm, _) = Host::new(Caps {
        dm: true,
        corpus: true,
        ..Caps::default()
    });
    assert_eq!(
        names(&client(dm, 0).await).await,
        ["await", "delegate", "workspace"]
    );
    assert!(lists("corpus", 0, DEFAULT_MAX_DEPTH, seat(true)));
    assert!(!lists("corpus", 0, DEFAULT_MAX_DEPTH, seat(false)));
    assert!(!lists("corpus", 1, DEFAULT_MAX_DEPTH, seat(true)));
}

/// The seat is asked at every call. A peer's turn in a warm session that listed the tool, and a sub-agent that calls
/// it unlisted, get `unavailable` and never reach the host; the same lead back in the person's seat (the control)
/// gets the host's answer.
#[tokio::test]
async fn a_peer_gets_unavailable_and_the_owner_gets_the_answer() {
    let (h, seen) = Host::new(seat(true));
    let c = client(h.clone(), 0).await;
    let (ok, text) = call(&c, search()).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "answered");
    assert_eq!(v["hits"].as_array().unwrap().len(), 1);
    h.own_seat.store(false, Ordering::SeqCst);
    let (ok, text) = call(&c, search()).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "unavailable", "{text}");
    assert!(v.get("hits").is_none(), "{text}");
    h.own_seat.store(true, Ordering::SeqCst);
    let child = client(h.clone(), 1).await;
    let (_, text) = call(&child, search()).await;
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "unavailable", "{text}");
    assert_eq!(
        seen.lock().unwrap().len(),
        1,
        "only the owner's call reached the host"
    );
    // A blank query, a read with no doc_id and an unknown action are refused before the host.
    let (ok, text) = call(&c, json!({ "action": "search", "query": "  " })).await;
    assert!(!ok && text.contains("query"), "{text}");
    let (ok, text) = call(&c, json!({ "action": "read" })).await;
    assert!(!ok && text.contains("doc_id"), "{text}");
    let (ok, text) = call(&c, json!({ "action": "burn" })).await;
    assert!(!ok && text.contains("search or read"), "{text}");
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn corpus_crosses_the_socket() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-corpus-")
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
    assert!(names(&c).await.contains(&"corpus".to_string()));
    let (ok, text) = call(&c, search()).await;
    assert!(ok, "{text}");
    assert!(text.contains("Refund policy"), "{text}");
    assert_eq!(seen.lock().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The local harness (`seqd`) answers from a real `corpus.db`: a search returns the tagged document to the person's
/// own seat (its reader holds every tag), a read pages the text, and the budget is clamped and honoured.
#[tokio::test]
async fn the_local_harness_answers_from_a_real_corpus() {
    use futures::FutureExt;
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-corpus-local-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let db = dir.join("corpus.db");
    let (doc_id, hidden_id) = {
        use sequence_core::corpus::summarize::Extractive;
        use sequence_core::corpus::{CorpusStore, Document};
        let mut s = CorpusStore::open(&db).unwrap();
        let wiki = s.source("folder", "wiki", "{}", "").unwrap();
        s.put_doc(
            &wiki,
            &Document {
                ext_id: "refunds.md".into(),
                title: "Refund policy".into(),
                author: "Ops".into(),
                ts: 1,
                url: "https://wiki/refunds".into(),
                acl: String::new(),
                text: "Refunds are paid within five days of the claim. Enterprise refunds need a review."
                    .into(),
            },
        )
        .unwrap();
        let ops = s.source("slack_export", "ops", "{}", "team:ops").unwrap();
        s.put_doc(
            &ops,
            &Document {
                ext_id: "ops:general:1".into(),
                title: "ops general".into(),
                author: "Ann".into(),
                ts: 2,
                url: String::new(),
                acl: String::new(),
                text: "Reminder: the refund window decision goes out tomorrow.".into(),
            },
        )
        .unwrap();
        assert_eq!(s.summarize_pending(&Extractive, 10).unwrap(), 2);
        (1i64, 2i64)
    };
    let store = sequence_core::Store::memory_db().unwrap();
    let here = store
        .create_thread_as("Alpha", "claude", None, "chat", Some(r"C:\work\alpha"))
        .unwrap();
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Deny }.boxed());
    let spawner: Spawner = Arc::new(|_a: Spawn| {
        async { Err::<Box<dyn seq_providers::Session>, String>("no sessions".into()) }.boxed()
    });
    let local = LocalHarness::new(store, approver, spawner, DEFAULT_MAX_DEPTH);
    local.bind_run("corpus-run-d0", here);
    let c = client(Arc::new(local.clone()), 0).await;
    assert!(
        !names(&c).await.contains(&"corpus".to_string()),
        "off by default"
    );
    local.serve_corpus(db.clone());
    let c = client(Arc::new(local), 0).await;
    assert!(names(&c).await.contains(&"corpus".to_string()));

    // The seat reads every tag: the team:ops document answers too.
    let (ok, text) = call(&c, search()).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "answered", "{text}");
    let sources: Vec<&str> = v["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["source"].as_str().unwrap())
        .collect();
    assert!(sources.contains(&"wiki"), "{text}");
    assert!(sources.contains(&"ops"), "the seat reads every tag: {text}");

    // A tiny budget still answers (the first hit is cut to it), never over.
    let (ok, text) = call(
        &c,
        json!({ "action": "search", "query": "refund", "budget": 100 }),
    )
    .await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "answered", "{text}");
    assert!(text.len() <= 1200, "{} bytes: {text}", text.len());

    // A read pages the document the hit named; a second page continues it.
    let (ok, text) = call(&c, json!({ "action": "read", "doc_id": doc_id })).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["doc"]["title"], "Refund policy", "{text}");
    assert_eq!(
        v["doc"]["text"].as_str().unwrap().len(),
        v["doc"]["total"].as_u64().unwrap() as usize,
        "the page is the whole small document"
    );

    // A read under another doc's tag still answers for the seat; a missing id says not_found.
    let (ok, text) = call(&c, json!({ "action": "read", "doc_id": hidden_id })).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["doc"]["source"], "ops", "{text}");
    let (ok, text) = call(&c, json!({ "action": "read", "doc_id": 999 })).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["status"], "not_found", "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
