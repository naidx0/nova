//! The `project_actions` harness tool: the project's one-click actions, run in the app where the person sees them.
//! Listed only where the host runs them, deferred behind `find_tools`/`use_tool`, carried over the harness socket,
//! refused in code by a host without them, and kept to its reads (`list`, `status`) in a read only run.
use async_trait::async_trait;
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::Arc;

fn caller() -> Caller {
    Caller {
        run_id: "run-1".into(),
        depth: 0,
    }
}

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// A host that runs the project's actions: every ask it gets is recorded.
struct WithActions {
    caps: Caps,
    asks: Mutex<Vec<Value>>,
}

fn host(caps: Caps) -> Arc<WithActions> {
    Arc::new(WithActions {
        caps,
        asks: Mutex::default(),
    })
}

fn actions_caps() -> Caps {
    Caps {
        actions: true,
        ..Caps::default()
    }
}

#[async_trait]
impl Harness for WithActions {
    async fn caps(&self, _: &Caller) -> Caps {
        self.caps
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Allow
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Err(HarnessError::Failed("none".into()))
    }
    async fn await_task(&self, _: &Caller, _: &str, _: u64) -> Result<TaskResult, HarnessError> {
        Err(HarnessError::Failed("none".into()))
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
    async fn project_actions(&self, _: &Caller, args: &Value) -> Result<Value, HarnessError> {
        self.asks.lock().unwrap().push(args.clone());
        Ok(match args["action"].as_str() {
            Some("list") => json!({"actions": [{"name": "npm run test", "kind": "test"}]}),
            _ => json!({"run": {"id": 1, "state": "succeeded", "code": 0}, "output": "3 passed"}),
        })
    }
}

/// A host that runs no actions: the trait's own answer.
struct Plain;

#[async_trait]
impl Harness for Plain {
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Allow
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Err(HarnessError::Failed("none".into()))
    }
    async fn await_task(&self, _: &Caller, _: &str, _: u64) -> Result<TaskResult, HarnessError> {
        Err(HarnessError::Failed("none".into()))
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
}

async fn client(h: Arc<dyn Harness>) -> rmcp::service::RunningService<rmcp::RoleClient, C> {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(h, caller(), DEFAULT_MAX_DEPTH);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

fn call(name: &str, arguments: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name.to_string())
        .with_arguments(arguments.as_object().unwrap().clone())
}

fn use_tool(name: &str, arguments: Value) -> CallToolRequestParams {
    call("use_tool", json!({"name": name, "arguments": arguments}))
}

fn text(r: &rmcp::model::CallToolResult) -> String {
    r.content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Only a host that runs actions lists the tool, behind `find_tools`/`use_tool` like the preview's, so the list every
/// turn carries does not grow. A read only run neither lists it nor finds it.
#[tokio::test]
async fn project_actions_is_listed_only_where_the_host_runs_them_and_defers_behind_find_tools() {
    assert!(!lists(
        "project_actions",
        0,
        DEFAULT_MAX_DEPTH,
        Caps::default()
    ));
    assert!(lists(
        "project_actions",
        0,
        DEFAULT_MAX_DEPTH,
        actions_caps()
    ));
    let read_only = Caps {
        read_only: true,
        ..actions_caps()
    };
    assert!(!lists("project_actions", 0, DEFAULT_MAX_DEPTH, read_only));
    let names = |caps: Caps| async move {
        HarnessServer::new(host(caps), caller(), DEFAULT_MAX_DEPTH)
            .listed_tools()
            .await
            .iter()
            .map(|t| t.name.to_string())
            .collect::<Vec<_>>()
    };
    let with = names(actions_caps()).await;
    assert!(!with.iter().any(|n| n == "project_actions"), "{with:?}");
    for pair in ["find_tools", "use_tool"] {
        assert!(with.iter().any(|n| n == pair), "{pair} in {with:?}");
    }
    let without = names(Caps::default()).await;
    assert!(
        !without
            .iter()
            .any(|n| n == "project_actions" || n == "find_tools"),
        "{without:?}"
    );
    let ro = names(read_only).await;
    assert!(
        !ro.iter()
            .any(|n| n == "project_actions" || n == "find_tools"),
        "{ro:?}"
    );
    // Served the way the server serves it: the actions add nothing to the listed names.
    assert_eq!(
        served_names(0, DEFAULT_MAX_DEPTH, actions_caps(), None),
        served_names(
            0,
            DEFAULT_MAX_DEPTH,
            Caps {
                preview: true,
                ..Caps::default()
            },
            None
        ),
    );
}

/// Found by a search and called through `use_tool` or by name, each ask reaches the host as it was made.
#[tokio::test]
async fn an_agent_finds_lists_and_runs_the_projects_actions_over_mcp() {
    let h = host(actions_caps());
    let c = client(h.clone()).await;
    let found = c
        .call_tool(call(
            "find_tools",
            json!({"query": "run the project's tests"}),
        ))
        .await
        .unwrap();
    let found: Vec<Value> = serde_json::from_str(&text(&found)).unwrap();
    assert!(
        found.iter().any(|t| t["name"] == "project_actions"),
        "{found:?}"
    );
    let listed = c
        .call_tool(use_tool("project_actions", json!({"action": "list"})))
        .await
        .unwrap();
    assert_ne!(listed.is_error, Some(true), "{listed:?}");
    assert!(text(&listed).contains("npm run test"), "{listed:?}");
    let ran = c
        .call_tool(call(
            "project_actions",
            json!({"action": "run", "name": "npm run test"}),
        ))
        .await
        .unwrap();
    assert!(text(&ran).contains("3 passed"), "{ran:?}");
    assert_eq!(
        *h.asks.lock().unwrap(),
        [
            json!({"action": "list"}),
            json!({"action": "run", "name": "npm run test"})
        ]
    );
    // Anything but the four asks is refused before the host hears of it.
    let r = c
        .call_tool(use_tool("project_actions", json!({"action": "deploy"})))
        .await;
    assert!(r.is_err() || r.unwrap().is_error == Some(true));
    assert_eq!(h.asks.lock().unwrap().len(), 2);
}

/// Fail closed: a host with no actions refuses in code, a run whose host has none cannot reach the tool through
/// `use_tool`, and a read only run keeps the reads alone, whatever its host offers.
#[tokio::test]
async fn a_missing_host_or_a_read_only_run_is_refused() {
    let e = Plain
        .project_actions(&caller(), &json!({"action": "list"}))
        .await
        .unwrap_err();
    assert!(e.to_string().contains("no project actions"), "{e}");
    let browser_only = host(Caps {
        browser: true,
        ..Caps::default()
    });
    let r = client(browser_only.clone())
        .await
        .call_tool(use_tool("project_actions", json!({"action": "list"})))
        .await
        .unwrap();
    assert_eq!(r.is_error, Some(true), "{r:?}");
    assert!(browser_only.asks.lock().unwrap().is_empty());
    let ro = host(Caps {
        read_only: true,
        ..actions_caps()
    });
    let c = client(ro.clone()).await;
    for ask in [
        json!({"action": "run", "name": "npm run test"}),
        json!({"action": "stop", "run": 1}),
    ] {
        let r = c
            .call_tool(call("project_actions", ask.clone()))
            .await
            .unwrap();
        assert_eq!(r.is_error, Some(true), "{ask}");
        assert!(text(&r).contains("only reads"), "{r:?}");
    }
    let r = c
        .call_tool(call(
            "project_actions",
            json!({"action": "status", "run": 1}),
        ))
        .await
        .unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
    assert_eq!(
        *ro.asks.lock().unwrap(),
        [json!({"action": "status", "run": 1})]
    );
}

/// `seqd mcp` reaches the app over the harness socket: the ask and its answer both cross it.
#[tokio::test]
async fn the_socket_carries_an_action_ask_and_its_answer() {
    let dir = tempfile::Builder::new()
        .prefix("seq-actions-sock-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("actions.sock");
    let h: Arc<dyn Harness> = host(actions_caps());
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, h).await });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let s = SocketHarness { path };
    let out = s
        .project_actions(&caller(), &json!({"action": "status", "run": 1}))
        .await
        .unwrap();
    assert_eq!(out["run"]["state"], "succeeded");
}
