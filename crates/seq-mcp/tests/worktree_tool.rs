//! The `worktree` tool (polish 3.1, decision D2): a lead reviews and lands a writing sub-agent's work, done in its
//! own git worktree. Listed only for a lead whose project is a git repository; the model can never force a discard.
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

/// A host whose capabilities a test sets and that records each `worktree` call.
#[derive(Default)]
struct Host {
    caps: Caps,
    calls: Mutex<Vec<(Caller, WorktreeArgs)>>,
    result: Mutex<Option<TaskResult>>,
}

#[async_trait::async_trait]
impl Harness for Host {
    async fn caps(&self, _: &Caller) -> Caps {
        self.caps
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Deny
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Err(HarnessError::Failed("no".into()))
    }
    async fn await_task(&self, _: &Caller, t: &str, _: u64) -> Result<TaskResult, HarnessError> {
        self.result
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| HarnessError::UnknownTask(t.into()))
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
    async fn worktree(&self, caller: &Caller, args: &WorktreeArgs) -> Result<Value, HarnessError> {
        self.calls
            .lock()
            .unwrap()
            .push((caller.clone(), args.clone()));
        Ok(json!({"action": args.action, "thread_id": args.thread_id}))
    }
}

fn git_lead() -> Caps {
    Caps {
        worktree: true,
        ..Caps::default()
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
            run_id: format!("run-d{depth}"),
            depth,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

async fn names(c: &rmcp::service::RunningService<rmcp::RoleClient, C>) -> Vec<String> {
    let mut v: Vec<String> = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    v.sort();
    v
}

async fn call(
    c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
    name: &'static str,
    args: Value,
) -> (bool, Value) {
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
    (
        r.is_error != Some(true),
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

/// Listed for a lead in a git project only: not without the capability (a folder that is not a repository, a host that
/// cannot say), not at the depth cap (nothing to delegate, so nothing to merge). The host says it over the socket too.
#[tokio::test]
async fn the_worktree_tool_is_listed_only_for_a_lead_in_a_git_project() {
    let lead = client(
        Arc::new(Host {
            caps: git_lead(),
            ..Host::default()
        }),
        0,
    )
    .await;
    assert!(names(&lead).await.contains(&"worktree".to_string()));
    let plain = client(Arc::new(Host::default()), 0).await;
    assert!(!names(&plain).await.contains(&"worktree".to_string()));
    let leaf = client(
        Arc::new(Host {
            caps: git_lead(),
            ..Host::default()
        }),
        DEFAULT_MAX_DEPTH,
    )
    .await;
    assert!(!names(&leaf).await.contains(&"worktree".to_string()));
    assert!(lists("worktree", 0, DEFAULT_MAX_DEPTH, git_lead()));
    assert!(!lists("worktree", 0, DEFAULT_MAX_DEPTH, Caps::default()));
    assert!(!lists(
        "worktree",
        DEFAULT_MAX_DEPTH,
        DEFAULT_MAX_DEPTH,
        git_lead()
    ));
    // Across the socket `seqd mcp` uses.
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-wt-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let h: Arc<dyn Harness> = Arc::new(Host {
        caps: git_lead(),
        ..Host::default()
    });
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, h).await });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let over = client(Arc::new(SocketHarness { path }), 0).await;
    assert!(names(&over).await.contains(&"worktree".to_string()));
}

/// A code review of a side thread goes through the tool's own dispatch, not only the host: `review` starts one and
/// `review_read` reads it, each reaching the host as the caller.
#[tokio::test]
async fn a_review_and_its_read_go_through_the_tools_dispatch() {
    let host = Arc::new(Host {
        caps: git_lead(),
        ..Host::default()
    });
    let c = client(host.clone(), 0).await;
    let desc = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "worktree")
        .and_then(|t| t.description.map(|d| d.to_string()))
        .unwrap_or_default();
    assert!(desc.contains("review_read"), "{desc}");
    for action in ["review", "review_read"] {
        let (ok, v) = call(&c, "worktree", json!({"action": action, "thread_id": 5})).await;
        assert!(ok, "{action}: {v}");
        assert_eq!(v["action"], action);
    }
    let calls = host.calls.lock().unwrap().clone();
    let actions: Vec<&str> = calls.iter().map(|(_, a)| a.action.as_str()).collect();
    assert_eq!(actions, ["review", "review_read"]);
    assert!(calls
        .iter()
        .all(|(who, a)| who.run_id == "run-d0" && a.thread_id == 5));
}

/// Each action reaches the host as the caller, over the socket too; a wrong action or a commit with no message is
/// refused before the host is asked; the schema offers no way to force a discard (only the person can).
#[tokio::test]
async fn the_worktree_tool_reaches_the_host_and_cannot_force() {
    let host = Arc::new(Host {
        caps: git_lead(),
        ..Host::default()
    });
    let c = client(host.clone(), 0).await;
    let tools = c.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "worktree").unwrap();
    let schema = serde_json::to_value(&*tool.input_schema).unwrap();
    assert!(
        !schema.to_string().contains("force"),
        "the model must not be offered a forced discard: {schema}"
    );
    let desc = tool.description.clone().unwrap_or_default();
    for action in ["diff", "commit", "merge", "discard"] {
        assert!(desc.contains(action), "{desc}");
    }
    for action in ["diff", "merge", "discard"] {
        let (ok, v) = call(&c, "worktree", json!({"action": action, "thread_id": 5})).await;
        assert!(ok, "{v}");
        assert_eq!(v["action"], action);
    }
    // A force sent anyway does not exist on the way to the host.
    let (ok, _) = call(
        &c,
        "worktree",
        json!({"action": "discard", "thread_id": 5, "force": true}),
    )
    .await;
    assert!(ok);
    let (ok, v) = call(
        &c,
        "worktree",
        json!({"action": "commit", "thread_id": 5, "message": "Add notes"}),
    )
    .await;
    assert!(ok, "{v}");
    let (ok, v) = call(&c, "worktree", json!({"action": "commit", "thread_id": 5})).await;
    assert!(!ok && v.to_string().contains("message"), "{v}");
    let (ok, v) = call(&c, "worktree", json!({"action": "push", "thread_id": 5})).await;
    assert!(
        !ok && v
            .to_string()
            .contains("diff, commit, merge, discard, review or review_read"),
        "{v}"
    );
    let calls = host.calls.lock().unwrap().clone();
    let actions: Vec<&str> = calls.iter().map(|(_, a)| a.action.as_str()).collect();
    assert_eq!(actions, ["diff", "merge", "discard", "discard", "commit"]);
    assert_eq!(calls[4].1.message.as_deref(), Some("Add notes"));
    assert!(calls
        .iter()
        .all(|(who, a)| who.run_id == "run-d0" && a.thread_id == 5));
    // The socket carries it the same way.
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-wt-call-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let remote = Arc::new(Host {
        caps: git_lead(),
        ..Host::default()
    });
    let h: Arc<dyn Harness> = remote.clone();
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, h).await });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let over = client(Arc::new(SocketHarness { path }), 0).await;
    let (ok, v) = call(
        &over,
        "worktree",
        json!({"action": "commit", "thread_id": 9, "message": "Land it"}),
    )
    .await;
    assert!(ok, "{v}");
    let got = remote.calls.lock().unwrap().clone();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].1.thread_id, 9);
    assert_eq!(got[0].1.message.as_deref(), Some("Land it"));
    // A harness with no worktrees (the default) refuses.
    struct Bare;
    #[async_trait::async_trait]
    impl Harness for Bare {
        async fn caps(&self, _: &Caller) -> Caps {
            git_lead()
        }
        async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
            Decision::Deny
        }
        async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
            Err(HarnessError::Failed("no".into()))
        }
        async fn await_task(
            &self,
            _: &Caller,
            t: &str,
            _: u64,
        ) -> Result<TaskResult, HarnessError> {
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
    }
    let bare = client(Arc::new(Bare), 0).await;
    let (ok, v) = call(&bare, "worktree", json!({"action": "diff", "thread_id": 1})).await;
    assert!(!ok && v.to_string().contains("worktree"), "{v}");
}

/// A writing child's `await` result names its branch and its diff stat, so the lead knows there is work to merge; a
/// result without them (a child that shared the folder) carries neither key.
#[tokio::test]
async fn await_gives_a_writing_childs_branch_and_diff_stat() {
    let host = Arc::new(Host::default());
    *host.result.lock().unwrap() = Some(TaskResult {
        thread_id: Some(12),
        branch: Some("seq/12".into()),
        diff: Some("1 file changed, +1 -0".into()),
        ..TaskResult::new("task-1", TaskStatus::Done, "saved notes.md")
    });
    let c = client(host.clone(), 0).await;
    let (ok, v) = call(&c, "await", json!({"task_id": "task-1"})).await;
    assert!(ok, "{v}");
    assert_eq!(v["branch"], "seq/12");
    assert_eq!(v["diff"], "1 file changed, +1 -0");
    *host.result.lock().unwrap() = Some(TaskResult::new("task-2", TaskStatus::Done, "read it"));
    let (_, v) = call(&c, "await", json!({"task_id": "task-2"})).await;
    assert!(v.get("branch").is_none() && v.get("diff").is_none(), "{v}");
}

/// Lean rules: the tool a git lead adds stays small (name, description and schema, as listed): 102 tokens when added.
#[tokio::test]
async fn the_worktree_tool_stays_small() {
    let c = client(
        Arc::new(Host {
            caps: git_lead(),
            ..Host::default()
        }),
        0,
    )
    .await;
    let tools = c.list_all_tools().await.unwrap();
    let tool = tools.iter().find(|t| t.name == "worktree").unwrap();
    let listed = serde_json::to_string(tool).unwrap();
    let tokens = sequence_core::context::estimate_tokens(&listed);
    assert!(
        tokens <= 105,
        "the worktree tool lists {tokens} tokens: {listed}"
    );
    // Positive control: the whole list is bigger than the one tool.
    let all = serde_json::to_string(&tools).unwrap();
    assert!(sequence_core::context::estimate_tokens(&all) > tokens);
}
