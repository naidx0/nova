//! Ticket 80: a request to see the person's chats in this app was declined. The agent in the
//! person's own chat lists, searches and reads the person's chats with one read-only harness tool, `chats`. It is listed
//! only where the host says the run is one of the person's own (`Caps::chats`: a bot's chat or a brief too, never a peer's
//! prompt) and only to the lead of that chat; anywhere else it is refused in code before the host, whatever was listed.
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

/// A host whose seat a test sets (and can change between calls, as a warm session's next turn can come from a peer), and
/// that records every `chats` call that reaches it.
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
                own_seat: AtomicBool::new(caps.chats),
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
            chats: self.own_seat.load(Ordering::SeqCst),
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
    async fn chats(&self, _: &Caller, a: &ChatsArgs) -> Result<Value, HarnessError> {
        self.seen.lock().unwrap().push(a.action.clone());
        Ok(json!({ "action": a.action, "query": a.query, "chat_id": a.chat_id }))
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
            run_id: format!("chat-run-d{depth}"),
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
            CallToolRequestParams::new("chats").with_arguments(args.as_object().unwrap().clone()),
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

fn seat(chats: bool) -> Caps {
    Caps {
        chats,
        ..Caps::default()
    }
}

#[tokio::test]
async fn the_lead_in_the_persons_own_chat_lists_chats_and_no_one_else_does() {
    let (own, _) = Host::new(seat(true));
    let c = client(own.clone(), 0).await;
    let listed = tools(&c).await;
    let t = listed
        .iter()
        .find(|t| t.name == "chats")
        .expect("the lead in the person's own chat lists chats");
    // Its description says what it does, so "what can you do inside this app" gets a real answer.
    let desc = t.description.clone().unwrap_or_default().to_string();
    for word in ["person's own chats", "list", "search", "read", "chat_id"] {
        assert!(desc.contains(word), "{word} missing from {desc:?}");
    }
    let schema = serde_json::to_value(&*t.input_schema).unwrap();
    assert_eq!(schema["required"], json!(["action"]), "{schema}");
    // The memory tool says it searches memory.
    let mem = listed.iter().find(|t| t.name == "memory").unwrap();
    let mem = mem.description.clone().unwrap_or_default().to_lowercase();
    // Changed contract (seq-surface slim): the description no longer repeats `action`; the arg names it.
    assert!(mem.contains("search") && mem.contains("memory"), "{mem}");
    // Not a sub-agent, not a peer's run, not a DM.
    assert!(!names(&client(own, 1).await)
        .await
        .contains(&"chats".to_string()));
    let (peer, _) = Host::new(seat(false));
    assert!(!names(&client(peer, 0).await)
        .await
        .contains(&"chats".to_string()));
    let dm = Caps {
        dm: true,
        chats: true,
        ..Caps::default()
    };
    let (dm, _) = Host::new(dm);
    assert_eq!(
        names(&client(dm, 0).await).await,
        ["await", "delegate", "workspace"]
    );
    assert!(lists("chats", 0, DEFAULT_MAX_DEPTH, seat(true)));
    assert!(!lists("chats", 0, DEFAULT_MAX_DEPTH, seat(false)));
    assert!(!lists("chats", 1, DEFAULT_MAX_DEPTH, seat(true)));
}

#[tokio::test]
async fn chats_answers_list_search_and_read_and_checks_its_input_first() {
    let (h, seen) = Host::new(seat(true));
    let c = client(h, 0).await;
    for args in [
        json!({ "action": "list" }),
        json!({ "action": "search", "query": "launch" }),
        json!({ "action": "read", "chat_id": 7 }),
    ] {
        let (ok, text) = call(&c, args.clone()).await;
        assert!(ok, "{args}: {text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["action"], args["action"], "{text}");
    }
    assert_eq!(*seen.lock().unwrap(), ["list", "search", "read"]);
    for (args, why) in [
        (json!({ "action": "delete" }), "list, search or read"),
        (json!({ "action": "search" }), "query"),
        (json!({ "action": "search", "query": "  " }), "query"),
        (json!({ "action": "read" }), "chat_id"),
    ] {
        let (ok, text) = call(&c, args.clone()).await;
        assert!(!ok && text.contains(why), "{args}: {text}");
    }
    assert_eq!(seen.lock().unwrap().len(), 3, "no refusal reached the host");
}

/// The peer refusal is in code, at every call: a warm session that listed `chats` for the person's turn and then serves
/// a peer's prompt is refused, and so is a sub-agent that calls it unlisted. Nothing reaches the host.
#[tokio::test]
async fn a_peers_turn_and_a_sub_agent_are_refused_before_the_host() {
    let (h, seen) = Host::new(seat(true));
    let c = client(h.clone(), 0).await;
    assert!(names(&c).await.contains(&"chats".to_string()));
    h.own_seat.store(false, Ordering::SeqCst);
    let (ok, text) = call(&c, json!({ "action": "list" })).await;
    assert!(!ok && text.contains("person's own agents"), "{text}");
    h.own_seat.store(true, Ordering::SeqCst);
    let child = client(h.clone(), 1).await;
    let (ok, text) = call(&child, json!({ "action": "list" })).await;
    assert!(!ok && text.contains("person's own agents"), "{text}");
    assert!(
        seen.lock().unwrap().is_empty(),
        "{:?}",
        seen.lock().unwrap()
    );
    // Control: the same lead, back in the person's own seat, is answered.
    let (ok, _) = call(&c, json!({ "action": "list" })).await;
    assert!(ok);
    assert_eq!(*seen.lock().unwrap(), ["list"]);
}

/// `seqd mcp` reaches the app over its socket: the seat arrives with the capabilities and `chats` is forwarded.
#[tokio::test]
async fn chats_crosses_the_socket() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-chats-")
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
    assert!(names(&c).await.contains(&"chats".to_string()));
    let (ok, text) = call(&c, json!({ "action": "search", "query": "launch" })).await;
    assert!(ok, "{text}");
    assert_eq!(*seen.lock().unwrap(), ["search"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The local harness (`seqd`) reads its own store: the caller's chat is left out, a private chat's words are found and
/// redacted, and each row names its chat. It serves `chats` only when switched on.
#[tokio::test]
async fn the_local_harness_reads_its_own_store_scoped_and_redacted() {
    use futures::FutureExt;
    let store = sequence_core::Store::memory_db().unwrap();
    let launch = store.create_thread("Launch plan", "claude", None).unwrap();
    store
        .add_message(
            launch,
            "agent",
            "text",
            "We picked Friday; key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
        )
        .unwrap();
    let here = store.create_thread("This chat", "claude", None).unwrap();
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Deny }.boxed());
    let spawner: Spawner = Arc::new(|_a: Spawn| {
        async { Err::<Box<dyn seq_providers::Session>, String>("no sessions".into()) }.boxed()
    });
    let local = LocalHarness::new(store, approver, spawner, DEFAULT_MAX_DEPTH);
    local.bind_run("chat-run-d0", here);
    let c = client(Arc::new(local.clone()), 0).await;
    assert!(
        !names(&c).await.contains(&"chats".to_string()),
        "off by default"
    );
    let (ok, _) = call(&c, json!({ "action": "list" })).await;
    assert!(!ok);
    local.serve_chats();
    let c = client(Arc::new(local), 0).await;
    assert!(names(&c).await.contains(&"chats".to_string()));
    let (ok, text) = call(&c, json!({ "action": "list" })).await;
    assert!(ok, "{text}");
    let v: Value = serde_json::from_str(&text).unwrap();
    let ids: Vec<i64> = v["chats"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["chat_id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids, vec![launch], "{text}");
    let (ok, text) = call(&c, json!({ "action": "search", "query": "picked friday" })).await;
    assert!(ok, "{text}");
    assert!(
        text.contains("Launch plan") && text.contains("picked Friday"),
        "{text}"
    );
    assert!(!text.contains("sk-ant-"), "{text}");
}
