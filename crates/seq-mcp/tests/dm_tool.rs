//! UI wave 2 slice 10: a direct message to an AI teammate runs its agent with one small, read-only harness
//! tool, `workspace`, that answers about the workspace (search chats and files, the control plane, usage, and the chats the
//! teammate is in). A DM run lists nothing else, every other harness tool is refused in code there, and no other run lists
//! `workspace`.
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// A host whose capabilities a test sets, and that records every call that reaches it, so a refusal is proven to stop
/// before the host (nothing written) and a `workspace` call is proven to arrive with its action.
struct Host {
    caps: Mutex<Caps>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Host {
    fn new(caps: Caps) -> (Arc<Self>, Arc<Mutex<Vec<String>>>) {
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        (
            Arc::new(Host {
                caps: Mutex::new(caps),
                seen: seen.clone(),
            }),
            seen,
        )
    }
    fn saw(&self, what: &str) {
        self.seen.lock().unwrap().push(what.to_string());
    }
}

#[async_trait::async_trait]
impl Harness for Host {
    async fn caps(&self, _: &Caller) -> Caps {
        *self.caps.lock().unwrap()
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        self.saw("approve");
        Decision::Deny
    }
    async fn delegate(&self, _: &Caller, a: &DelegateArgs) -> Result<String, HarnessError> {
        self.saw(&format!(
            "delegate:{}:{}",
            a.title.as_deref().unwrap_or_default(),
            a.model.as_deref().unwrap_or_default()
        ));
        Ok("task-1".into())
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
        self.saw("memory_read");
        Ok(vec![])
    }
    async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
        self.saw("memory_write");
        Ok(())
    }
    async fn teammate_memory(
        &self,
        _: &Caller,
        _: &TeammateMemoryArgs,
    ) -> Result<Value, HarnessError> {
        self.saw("teammate_memory");
        Ok(json!({}))
    }
    async fn artifact(&self, _: &Caller, _: ArtifactArgs) -> Result<ArtifactRef, HarnessError> {
        self.saw("artifact");
        Err(HarnessError::Failed("no".into()))
    }
    async fn show(&self, _: &Caller, _: &str, _: &Value) -> Result<(), HarnessError> {
        self.saw("show");
        Ok(())
    }
    async fn workspace(&self, _: &Caller, a: &WorkspaceArgs) -> Result<Value, HarnessError> {
        self.saw(&format!("workspace:{}", a.action));
        Ok(json!({ "action": a.action, "query": a.query }))
    }
    async fn run_search(
        &self,
        _: &Caller,
        _: &str,
        _: Option<i64>,
        _: &[sequence_core::runlog::Kind],
        _: u32,
    ) -> Result<Vec<sequence_core::runlog::Hit>, HarnessError> {
        self.saw("run_search");
        Err(HarnessError::Failed("host".into()))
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
            run_id: format!("dm-run-d{depth}"),
            depth,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

async fn names(c: &rmcp::service::RunningService<rmcp::RoleClient, C>) -> Vec<String> {
    let mut n: Vec<String> = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    n.sort();
    n
}

async fn call(
    c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
    name: &'static str,
    args: Value,
) -> (bool, String) {
    let r = c
        .call_tool(
            CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone()),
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

/// Every capability a host can have, so a DM's list is shown to drop all of them, not only the ones that were off.
fn everything(dm: bool) -> Caps {
    Caps {
        ask_tools: true,
        browser: true,
        computer: true,
        teammate: true,
        worktree: true,
        dm,
        chats: true,
        team: true,
        brain: true,
        corpus: true,
        research: true,
        preview: true,
        routine: false,
        actions: true,
        read_only: false,
    }
}

#[tokio::test]
async fn a_teammates_dm_lists_the_workspace_read_and_its_own_memory() {
    let (dm, _) = Host::new(everything(true));
    let c = client(dm, 0).await;
    assert_eq!(
        names(&c).await,
        ["await", "delegate", "teammate_memory", "workspace"]
    );
    // Its one tool says what it answers: search (chats and files), control (running and idle), usage and chats.
    let tools = c.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "workspace").unwrap();
    let desc = tool.description.clone().unwrap_or_default().to_string();
    for word in ["search", "control", "usage", "chats", "Read-only"] {
        assert!(desc.contains(word), "{word} missing from {desc:?}");
    }
    let schema = serde_json::to_value(&*tool.input_schema).unwrap();
    assert_eq!(schema["required"], json!(["action"]), "{schema}");
    // No other run lists it: a lead with every capability, and a child at the depth cap.
    let (lead, _) = Host::new(everything(false));
    assert!(!names(&client(lead.clone(), 0).await)
        .await
        .contains(&"workspace".to_string()));
    assert!(!names(&client(lead, DEFAULT_MAX_DEPTH).await)
        .await
        .contains(&"workspace".to_string()));
    // The count Settings shows is still the most a run lists (a DM keeps its smaller list).
    assert!(!lists("workspace", 0, DEFAULT_MAX_DEPTH, everything(false)));
    assert!(lists("workspace", 0, DEFAULT_MAX_DEPTH, everything(true)));
    for t in [
        "memory",
        "artifact",
        "show",
        "browser_open",
        "browser_read",
        "find_tools",
        "use_tool",
        "computer",
        "worktree",
        "thread",
        "handoff",
        "inbox",
        "request_tools",
        "run_search",
        "run_read",
    ] {
        assert!(
            !lists(t, 0, DEFAULT_MAX_DEPTH, everything(true)),
            "a DM lists {t}"
        );
    }
}

#[tokio::test]
async fn the_workspace_tool_answers_search_control_usage_and_chats() {
    let (h, seen) = Host::new(everything(true));
    let c = client(h, 0).await;
    for action in ["search", "control", "usage", "chats"] {
        let (ok, text) = call(
            &c,
            "workspace",
            json!({ "action": action, "query": "launch" }),
        )
        .await;
        assert!(ok, "{action}: {text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["action"], action, "{text}");
    }
    assert_eq!(
        *seen.lock().unwrap(),
        [
            "workspace:search",
            "workspace:control",
            "workspace:usage",
            "workspace:chats"
        ]
    );
    // An action it does not have is refused before the host, with the four it has.
    let (ok, text) = call(&c, "workspace", json!({ "action": "delete" })).await;
    assert!(
        !ok && text.contains("search, control, usage, chats, read or file"),
        "{text}"
    );
    // search needs words to look for.
    let (ok, text) = call(&c, "workspace", json!({ "action": "search" })).await;
    assert!(!ok && text.contains("query"), "{text}");
    assert_eq!(
        seen.lock().unwrap().len(),
        4,
        "neither refusal reached the host"
    );
}

/// The DM boundary in code, not only in the list: every harness tool but workspace, teammate memory, delegate and await
/// is refused before it reaches the host, so nothing is written, published or shown.
#[tokio::test]
async fn a_dm_refuses_every_tool_that_is_not_listed() {
    let (h, seen) = Host::new(everything(true));
    let c = client(h, 0).await;
    for (tool, args) in [
        (
            "memory",
            json!({ "action": "write", "scope": "personal", "key": "k", "body": "b" }),
        ),
        (
            "memory_write",
            json!({ "scope": "personal", "key": "k", "body": "b" }),
        ),
        ("memory", json!({ "action": "search", "query": "x" })),
        ("artifact", json!({ "kind": "md", "content": "# x" })),
        ("show", json!({ "kind": "stats", "data": {} })),
        ("approve", json!({ "tool_name": "Bash", "input": {} })),
        ("run_search", json!({ "query": "x" })),
        ("run_read", json!({ "thread_id": 1 })),
    ] {
        let (ok, text) = call(&c, tool, args).await;
        assert!(!ok, "{tool} answered in a DM: {text}");
        assert!(
            text.contains("only reads the workspace or starts work"),
            "{tool}: {text}"
        );
    }
    assert!(
        seen.lock().unwrap().is_empty(),
        "{:?}",
        seen.lock().unwrap()
    );
}

/// The one work-start path answers in a DM: delegate reaches the host and await asks for its task.
#[tokio::test]
async fn a_dm_delegates_through_the_one_work_start_path() {
    let (h, seen) = Host::new(everything(true));
    let c = client(h, 0).await;
    let (ok, text) = call(
        &c,
        "delegate",
        json!({ "agent": "claude", "prompt": "draw", "title": "tree drawing", "model": "Sonnet 5.5" }),
    )
    .await;
    assert!(ok && text.contains("task-1"), "{text}");
    assert_eq!(*seen.lock().unwrap(), ["delegate:tree drawing:Sonnet 5.5"]);
}

/// Changed contract (the teammate memory tool was not available in a DM): a DM answers its own memory.
#[tokio::test]
async fn a_dm_keeps_its_teammates_own_memory() {
    let (h, seen) = Host::new(everything(true));
    let c = client(h, 0).await;
    let (ok, text) = call(
        &c,
        "teammate_memory",
        json!({ "action": "add", "text": "x" }),
    )
    .await;
    assert!(ok, "{text}");
    assert_eq!(*seen.lock().unwrap(), ["teammate_memory"]);
    let (h, _) = Host::new(Caps {
        teammate: false,
        ..everything(true)
    });
    assert_eq!(
        names(&client(h, 0).await).await,
        ["await", "delegate", "workspace"]
    );
}

/// Outside a DM, `workspace` is refused (hiding a tool never replaces its check), and the other tools answer as before.
#[tokio::test]
async fn workspace_is_refused_outside_a_dm() {
    let (h, seen) = Host::new(everything(false));
    let c = client(h, 0).await;
    let (ok, text) = call(&c, "workspace", json!({ "action": "usage" })).await;
    assert!(!ok && text.contains("direct message"), "{text}");
    let (ok, _) = call(&c, "memory", json!({ "action": "search", "query": "x" })).await;
    assert!(ok);
    assert_eq!(*seen.lock().unwrap(), ["memory_read"]);
}

/// `seqd mcp` reaches the app over its socket: the DM flag arrives with the capabilities and `workspace` is forwarded.
#[tokio::test]
async fn workspace_crosses_the_socket() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-dm-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let (h, seen) = Host::new(everything(true));
    let host: Arc<dyn Harness> = h;
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, host).await });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let c = client(Arc::new(SocketHarness { path }), 0).await;
    assert_eq!(
        names(&c).await,
        ["await", "delegate", "teammate_memory", "workspace"]
    );
    let (ok, text) = call(&c, "workspace", json!({ "action": "control" })).await;
    assert!(ok, "{text}");
    let (ok, text) = call(
        &c,
        "delegate",
        json!({ "agent": "claude", "prompt": "draw", "title": "tree drawing", "model": "Sonnet 5.5" }),
    )
    .await;
    assert!(ok && text.contains("task-1"), "{text}");
    assert_eq!(
        *seen.lock().unwrap(),
        ["workspace:control", "delegate:tree drawing:Sonnet 5.5"]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_pilot_proposal_fits_the_same_dm_budget() {
    let (h, _) = Host::new(Caps {
        routine: true,
        team: false,
        read_only: true,
        ..everything(true)
    });
    let c = client(h, 0).await;
    assert_eq!(
        names(&c).await,
        [
            "await",
            "delegate",
            "routine_set",
            "teammate_memory",
            "workspace"
        ]
    );
    let listed = serde_json::to_string(&c.list_all_tools().await.unwrap()).unwrap();
    let tokens = sequence_core::context::estimate_tokens(&listed);
    eprintln!("DM with routine: {} bytes, {tokens} tokens", listed.len());
    assert!(tokens <= 625, "{listed}");
}

/// Lean by default: a DM's whole tool list (name, description, schema) stays under its own small ceiling, and adding the
/// DM tool changed no other run's list (`harness.rs` `prompt_sizes_stay_under_budget_per_scenario` keeps its ceilings).
#[tokio::test]
async fn a_dms_tool_list_stays_small() {
    let (h, _) = Host::new(everything(true));
    let c = client(h, 0).await;
    let listed = serde_json::to_string(&c.list_all_tools().await.unwrap()).unwrap();
    let tokens = sequence_core::context::estimate_tokens(&listed);
    // Measured 2419 bytes, 605 tokens once the delegate wording slimmed to what picks the tool (Nov 27 2026); the ceiling sits just above, so a wordy edit fails here.
    eprintln!("dm tool list: {} bytes, {tokens} tokens", listed.len());
    assert!(tokens <= 625, "a DM's tool list is {tokens} tokens");
}

/// A Pilot's direct message keeps its thread's tools, read-only as the scope already makes them (a slimmer
/// delegate surface briefly hid them; they are the DM's own thread, harmless to read): `thread_read`, `whereami`,
/// `settings_read` and `memory_query` list beside `delegate`/`await`/`workspace`/`teammate_memory`, the writes
/// (`thread_post`, `thread_child`, `settings_change`, ...) stay unlisted and refused, and `delegate` remains the
/// one way work starts.
#[tokio::test]
async fn a_dm_keeps_its_threads_read_only_tools() {
    let dir = tempfile::tempdir().unwrap();
    let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: true,
        on_its_own: false,
    };
    let thread = seq_mcp::thread::ThreadServer::new(Arc::new(Mutex::new(store)), scope);
    let (h, _) = Host::new(everything(true));
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        h,
        Caller {
            run_id: "dm-thread-tools".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    )
    .with_thread(thread);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let got = names(&c).await;
    for n in [
        "await",
        "delegate",
        "teammate_memory",
        "workspace",
        "memory_query",
        "settings_read",
        "thread_read",
        "whereami",
    ] {
        assert!(got.iter().any(|x| x == n), "{n} listed in {got:?}");
    }
    for n in [
        "approval_ask",
        "goal_set",
        "settings_change",
        "thread_child",
        "thread_post",
        "tickets_create",
        "agent_spawn",
        "agent_wait",
    ] {
        assert!(
            !got.iter().any(|x| x == n),
            "{n} is a write or a duplicate: {got:?}"
        );
    }
    let (ok, _) = call(&c, "thread_read", json!({})).await;
    assert!(ok, "a read answers in the DM");
    let (ok, text) = call(&c, "thread_post", json!({ "text": "hi" })).await;
    assert!(!ok, "a write is refused in the DM: {text}");
}

/// A caps reply is asked again at every call, and one that fails must only ever tighten: a DM whose next reply
/// reports nothing (the shape a failed socket fetch answers) still refuses `run_search` before the host, keeps
/// the read it does serve, and gains the failed reply's read only on top.
#[tokio::test]
async fn a_dm_keeps_its_restrictions_when_a_caps_refresh_fails() {
    let (h, seen) = Host::new(everything(true));
    let c = client(h.clone(), 0).await;
    // The DM flag is established at the first listing.
    assert_eq!(
        names(&c).await,
        ["await", "delegate", "teammate_memory", "workspace"]
    );
    // What a failed caps fetch answers: read only, and none of the rest.
    *h.caps.lock().unwrap() = Caps {
        read_only: true,
        ..Caps::default()
    };
    let (ok, text) = call(&c, "run_search", json!({ "query": "x" })).await;
    assert!(
        !ok && text.contains("only reads the workspace or starts work"),
        "run_search after a failed refresh: {text}"
    );
    let (ok, text) = call(
        &c,
        "memory",
        json!({ "action": "write", "scope": "personal", "key": "k", "body": "b" }),
    )
    .await;
    assert!(!ok && text.contains("only reads"), "write after it: {text}");
    assert!(
        !seen.lock().unwrap().contains(&"run_search".to_string()),
        "run_search reached the host: {:?}",
        seen.lock().unwrap()
    );
    // The DM's own read still answers: a kept restriction drops nothing the run may do.
    let (ok, text) = call(&c, "workspace", json!({ "action": "usage" })).await;
    assert!(ok, "workspace after a failed refresh: {text}");
}
