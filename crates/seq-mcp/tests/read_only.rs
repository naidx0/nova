//! A run its host marks read only (`Caps::read_only`: a read only Pilot's, a plan turn's, a run outside a coding
//! thread's) lists and makes only reads. The listing drops every tool whose calls are all writes, a call to one is
//! refused in code before it reaches the host, and the tools that both read and write refuse their write actions.
//! Delegation stays: the child inherits read only.

use rmcp::model::CallToolRequestParams;
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> rmcp::model::ClientConfig {
        rmcp::model::ClientConfig::default()
    }
}

/// A host that records every call it is asked (name, or `name:action`), so a refusal in code is told from a call
/// that reached the harness.
struct Hit {
    caps: Caps,
    seen: Mutex<Vec<String>>,
}
impl Hit {
    fn note(&self, what: String) {
        self.seen.lock().unwrap().push(what);
    }
    fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}
#[async_trait::async_trait]
impl Harness for Hit {
    async fn caps(&self, _: &Caller) -> Caps {
        self.caps
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        self.note("approve".into());
        Decision::Allow
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        self.note("delegate".into());
        Ok("task-1".into())
    }
    async fn await_task(&self, _: &Caller, t: &str, _: u64) -> Result<TaskResult, HarnessError> {
        Err(HarnessError::UnknownTask(t.into()))
    }
    async fn threads(&self, _: &Caller) -> Result<Vec<TeamThread>, HarnessError> {
        self.note("threads".into());
        Ok(vec![])
    }
    async fn thread_read(
        &self,
        _: &Caller,
        _: i64,
        _: u32,
    ) -> Result<TeamTranscript, HarnessError> {
        self.note("thread_read".into());
        Err(HarnessError::NoTeam("none".into()))
    }
    async fn thread_message(&self, _: &Caller, _: i64, _: &str) -> Result<String, HarnessError> {
        self.note("thread_message".into());
        Ok("task-2".into())
    }
    async fn thread_archive(
        &self,
        _: &Caller,
        _: i64,
        _: bool,
    ) -> Result<TeamThread, HarnessError> {
        self.note("thread_archive".into());
        Err(HarnessError::NoTeam("none".into()))
    }
    async fn thread_stop(&self, _: &Caller, _: i64) -> Result<TeamThread, HarnessError> {
        self.note("thread_stop".into());
        Err(HarnessError::NoTeam("none".into()))
    }
    async fn handoff(&self, _: &Caller, _: i64, _: &str, _: &str) -> Result<i64, HarnessError> {
        self.note("handoff".into());
        Ok(1)
    }
    async fn inbox(&self, _: &Caller) -> Result<InboxView, HarnessError> {
        self.note("inbox".into());
        Err(HarnessError::NoTeam("none".into()))
    }
    async fn memory_read(
        &self,
        _: &Caller,
        _: &str,
        _: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        self.note("memory_read".into());
        Ok(vec![])
    }
    async fn memory_write(&self, _: &Caller, _: MemoryEntry) -> Result<(), HarnessError> {
        self.note("memory_write".into());
        Ok(())
    }
    async fn teammate_memory(
        &self,
        _: &Caller,
        a: &TeammateMemoryArgs,
    ) -> Result<Value, HarnessError> {
        self.note(format!("teammate_memory:{}", a.action));
        Ok(json!({}))
    }
    async fn team(&self, _: &Caller, a: &TeamArgs) -> Result<Value, HarnessError> {
        self.note(format!("team:{}", a.action));
        Ok(json!({}))
    }
    async fn worktree(&self, _: &Caller, a: &WorktreeArgs) -> Result<Value, HarnessError> {
        self.note(format!("worktree:{}", a.action));
        Ok(json!({}))
    }
    async fn bot_create(&self, _: &Caller, _: &BotCreateArgs) -> Result<Value, HarnessError> {
        self.note("bot_create".into());
        Ok(json!({}))
    }
    async fn browser(&self, _: &Caller, _: &BrowserArgs) -> Result<BrowserOut, HarnessError> {
        self.note("browser".into());
        Err(HarnessError::Failed("host".into()))
    }
    async fn computer(&self, _: &Caller, _: &Value) -> Result<ComputerOut, HarnessError> {
        self.note("computer".into());
        Err(HarnessError::Failed("host".into()))
    }
    async fn request_tool(&self, _: &Caller, t: &str) -> Result<(), HarnessError> {
        self.note(format!("request_tool:{t}"));
        Ok(())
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

/// Every capability on, but `read_only`: the listing keeps only reads, the run's own output and delegation. The
/// all-write tools drop out; the tools that both read and write stay listed (their write actions refuse at the call).
#[tokio::test]
async fn a_read_only_run_lists_only_reads_and_delegation() {
    let ro = Caps {
        browser: true,
        computer: true,
        teammate: true,
        worktree: true,
        ask_tools: true,
        chats: true,
        team: true,
        brain: true,
        corpus: true,
        read_only: true,
        ..Caps::default()
    };
    for t in [
        "handoff",
        "bot_create",
        "request_tools",
        "computer",
        "browser_open",
        "browser_navigate",
        "browser_click",
        "browser_write",
        "browser_act",
        "browser_screenshot",
        "browser_evaluate",
        "browser_read",
    ] {
        assert!(!lists(t, 0, DEFAULT_MAX_DEPTH, ro), "{t} listed");
    }
    for t in [
        "delegate",
        "await",
        "thread",
        "inbox",
        "memory",
        "teammate_memory",
        "worktree",
        "team",
        "artifact",
        "show",
        "run_search",
        "run_read",
        "chats",
        "query_user_brain",
        "corpus",
        "repo",
    ] {
        assert!(lists(t, 0, DEFAULT_MAX_DEPTH, ro), "{t} not listed");
    }
    // The served list over the wire agrees.
    let h = Arc::new(Hit {
        caps: ro,
        seen: Default::default(),
    });
    let c = client(h, 0).await;
    let names: Vec<String> = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for t in ["handoff", "bot_create", "request_tools", "computer"] {
        assert!(!names.iter().any(|n| n == t), "{t} listed");
    }
    assert!(
        !names.iter().any(|n| n.starts_with("browser_")),
        "a browser tool listed: {names:?}"
    );
    for t in ["delegate", "thread", "memory", "worktree", "team", "show"] {
        assert!(names.iter().any(|n| n == t), "{t} not listed");
    }
    // The deferred browser pair goes with them: a read only run neither lists nor calls `find_tools` or `use_tool`
    // (the caps turn `browser` off on such a run, and the gate draws the same line whatever the caps say).
    for t in ["find_tools", "use_tool"] {
        assert!(!lists(t, 0, DEFAULT_MAX_DEPTH, ro), "{t} listed");
        assert!(!names.iter().any(|n| n == t), "{t} listed");
        let (ok, text) = call(&c, t, json!({ "query": "x", "name": "browser_click" })).await;
        assert!(!ok && text.contains("only reads"), "{t}: {text}");
    }
}

/// A read only run's write calls never reach the host (each answered with the read-only refusal), its reads and its
/// delegation do, and a run the host does not mark is unchanged: the same calls reach it.
#[tokio::test]
async fn a_read_only_runs_writes_are_refused_and_its_reads_reach_the_host() {
    let caps = Caps {
        browser: true,
        computer: true,
        worktree: true,
        team: true,
        read_only: true,
        ..Caps::default()
    };
    let h = Arc::new(Hit {
        caps,
        seen: Default::default(),
    });
    let c = client(h.clone(), 0).await;
    for (tool, args) in [
        (
            "memory_write",
            json!({"scope": "agent", "key": "k", "body": "b"}),
        ),
        (
            "memory",
            json!({"action": "write", "scope": "agent", "key": "k", "body": "b"}),
        ),
        ("teammate_memory", json!({"action": "add", "text": "t"})),
        ("teammate_memory", json!({"action": "remove", "id": 1})),
        (
            "worktree",
            json!({"action": "commit", "thread_id": 1, "message": "m"}),
        ),
        ("worktree", json!({"action": "merge", "thread_id": 1})),
        ("worktree", json!({"action": "discard", "thread_id": 1})),
        // Starting a review starts a run: not a read.
        ("worktree", json!({"action": "review", "thread_id": 1})),
        ("thread", json!({"action": "archive", "thread_id": 1})),
        ("thread", json!({"action": "stop", "thread_id": 1})),
        ("thread_archive", json!({"thread_id": 1})),
        ("handoff", json!({"to": 1, "body": "b"})),
        ("team", json!({"action": "add", "id": "t", "title": "x"})),
        ("team", json!({"action": "claim", "id": "t"})),
        ("team", json!({"action": "release", "id": "t"})),
        ("team", json!({"action": "done", "id": "t"})),
        ("team", json!({"action": "handoff", "to": "a", "body": "b"})),
        ("bot_create", json!({"name": "b", "instructions": "i"})),
        ("computer", json!({"action": "screenshot"})),
        ("browser_read", json!({})),
        ("request_tools", json!({"tool": "browser"})),
    ] {
        let (ok, text) = call(&c, tool, args).await;
        assert!(!ok && text.contains("only reads"), "{tool}: {text}");
    }
    assert!(
        h.seen().is_empty(),
        "a write call reached the host: {:?}",
        h.seen()
    );
    for (tool, args, want) in [
        (
            "memory",
            json!({"action": "search", "query": "q"}),
            "memory_read",
        ),
        (
            "teammate_memory",
            json!({"action": "list"}),
            "teammate_memory:list",
        ),
        (
            "worktree",
            json!({"action": "diff", "thread_id": 1}),
            "worktree:diff",
        ),
        (
            "worktree",
            json!({"action": "review_read", "thread_id": 1}),
            "worktree:review_read",
        ),
        ("thread", json!({"action": "list"}), "threads"),
        (
            "thread",
            json!({"action": "message", "thread_id": 1, "prompt": "go"}),
            "thread_message",
        ),
        ("inbox", json!({}), "inbox"),
        (
            "delegate",
            json!({"agent": "codex", "prompt": "hi"}),
            "delegate",
        ),
    ] {
        let before = h.seen().len();
        call(&c, tool, args).await;
        assert!(
            h.seen().len() > before && h.seen().contains(&want.to_string()),
            "{tool} never reached the host: {:?}",
            h.seen()
        );
    }
    // A run the host does not mark keeps every tool: the same write calls reach it.
    let plain = Arc::new(Hit {
        caps: Caps {
            browser: true,
            computer: true,
            worktree: true,
            team: true,
            ..Caps::default()
        },
        seen: Default::default(),
    });
    let c = client(plain.clone(), 0).await;
    for (tool, args) in [
        (
            "memory_write",
            json!({"scope": "agent", "key": "k", "body": "b"}),
        ),
        (
            "worktree",
            json!({"action": "commit", "thread_id": 1, "message": "m"}),
        ),
        ("team", json!({"action": "handoff", "to": "a", "body": "b"})),
        ("handoff", json!({"to": 1, "body": "b"})),
        ("browser_read", json!({})),
    ] {
        call(&c, tool, args).await;
    }
    for want in [
        "memory_write",
        "worktree:commit",
        "team:handoff",
        "handoff",
        "browser",
    ] {
        assert!(
            plain.seen().contains(&want.to_string()),
            "{want} never reached the host: {:?}",
            plain.seen()
        );
    }
}

/// The run's `Caps::read_only` gates the merged thread tools too, not only the thread scope's own flag: a scope is
/// fixed at launch, and a turn marked read only after that (a fresh plan turn, a run handed its code elsewhere) would
/// otherwise keep writable thread tools. A read only run neither lists nor makes the thread writes, whatever its
/// scope says, and its thread reads still route; a writable run's scope still lists them.
#[tokio::test]
async fn a_read_only_runs_thread_writes_are_refused_whatever_its_scope_says() {
    let dir = tempfile::tempdir().unwrap();
    let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    // A stale scope: the run's caps say read only but the scope it launched with says writable.
    let stale_scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: false,
    };
    let thread = thread::ThreadServer::new(Arc::new(Mutex::new(store)), stale_scope);
    let h = Arc::new(Hit {
        caps: Caps {
            read_only: true,
            ..Caps::default()
        },
        seen: Default::default(),
    });
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        h,
        Caller {
            run_id: "plan-turn".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    )
    .with_thread(thread);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let names: Vec<String> = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for w in [
        "tickets_create",
        "thread_post",
        "thread_child",
        "goal_set",
        "settings_change",
        "approval_ask",
        "agent_spawn",
        "agent_wait",
    ] {
        assert!(
            !names.iter().any(|n| n == w),
            "{w} listed on a read only run: {names:?}"
        );
    }
    for r in ["thread_read", "whereami", "settings_read", "memory_query"] {
        assert!(names.iter().any(|n| n == r), "{r} not listed: {names:?}");
    }
    // A write call is refused before either router; a read still routes to the thread server.
    let (ok, text) = call(&c, "tickets_create", json!({"title": "t", "body": "b"})).await;
    assert!(!ok && text.contains("only reads"), "tickets_create: {text}");
    let (ok, text) = call(&c, "thread_read", json!({})).await;
    assert!(ok, "a thread read still routes: {text}");
    // Control: a run the host does not mark keeps its writable scope's tools.
    let store = sequence_core::Store::open(dir.path().join("s2.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: false,
    };
    let thread = thread::ThreadServer::new(Arc::new(Mutex::new(store)), scope);
    let h = Arc::new(Hit {
        caps: Caps::default(),
        seen: Default::default(),
    });
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        h,
        Caller {
            run_id: "coding-turn".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    )
    .with_thread(thread);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let names: Vec<String> = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for w in ["tickets_create", "thread_post"] {
        assert!(names.iter().any(|n| n == w), "{w} not listed: {names:?}");
    }
}

/// A read only listing keeps the tools that both read and write — but their descriptors offer only what
/// `seq_call_read` serves: the description names the read actions alone, the schema's `action` enum is the reads,
/// and the properties only a write takes are gone. A writable run's descriptors are unchanged.
#[tokio::test]
async fn a_read_only_run_lists_mixed_tools_with_only_their_read_actions() {
    let caps = Caps {
        read_only: true,
        teammate: true,
        worktree: true,
        team: true,
        ..Caps::default()
    };
    let h = Arc::new(Hit {
        caps,
        seen: Default::default(),
    });
    let c = client(h, 0).await;
    let tools = c.list_all_tools().await.unwrap();
    let find = |name: &str| {
        tools
            .iter()
            .find(|t| t.name.as_ref() == name)
            .unwrap_or_else(|| panic!("{name} not listed"))
    };
    let actions = |t: &rmcp::model::Tool| -> Vec<String> {
        Value::Object((*t.input_schema).clone())
            .pointer("/properties/action/enum")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let desc = |t: &rmcp::model::Tool| t.description.as_deref().unwrap_or_default().to_string();
    let props = |t: &rmcp::model::Tool| -> Vec<String> {
        let mut v: Vec<String> = Value::Object((*t.input_schema).clone())
            .pointer("/properties")
            .and_then(Value::as_object)
            .map(|o| o.keys().cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    };

    let memory = find("memory");
    assert!(!desc(memory).contains("write"), "memory: {}", desc(memory));
    assert_eq!(actions(memory), ["search"]);
    // key, body, project and aliases are a write's alone.
    assert_eq!(props(memory), ["action", "limit", "query", "scope"]);
    let teammate_memory = find("teammate_memory");
    assert!(
        !desc(teammate_memory).contains("add") && !desc(teammate_memory).contains("remove"),
        "teammate_memory: {}",
        desc(teammate_memory)
    );
    assert_eq!(actions(teammate_memory), ["list"]);
    // text is an add's and id a remove's.
    assert_eq!(props(teammate_memory), ["action", "scope"]);
    let worktree = find("worktree");
    assert!(
        !desc(worktree).contains("commit")
            && !desc(worktree).contains("merge")
            && !desc(worktree).contains("discard"),
        "worktree: {}",
        desc(worktree)
    );
    assert_eq!(actions(worktree), ["diff", "review_read"]);
    // message is a commit's alone.
    assert_eq!(props(worktree), ["action", "thread_id"]);
    let thread = find("thread");
    assert!(
        !desc(thread).contains("archive") && !desc(thread).contains("stop"),
        "thread: {}",
        desc(thread)
    );
    assert_eq!(actions(thread), ["list", "read", "message"]);
    // archived is an archive's alone; message still takes its prompt.
    assert_eq!(props(thread), ["action", "limit", "prompt", "thread_id"]);
    let team = find("team");
    assert!(
        !desc(team).contains("add {") && !desc(team).contains("handoff"),
        "team: {}",
        desc(team)
    );
    assert_eq!(actions(team), ["who", "board"]);
    // who and board take nothing; id, to, body, title and blocked_by are a write's.
    assert_eq!(props(team), ["action"]);

    // Control: a writable run's descriptors keep their write actions.
    let h = Arc::new(Hit {
        caps: Caps {
            teammate: true,
            worktree: true,
            team: true,
            ..Caps::default()
        },
        seen: Default::default(),
    });
    let c = client(h, 0).await;
    let tools = c.list_all_tools().await.unwrap();
    let find = |name: &str| {
        tools
            .iter()
            .find(|t| t.name.as_ref() == name)
            .unwrap_or_else(|| panic!("{name} not listed"))
    };
    assert!(desc(find("memory")).contains("write"));
    assert!(desc(find("worktree")).contains("commit"));
    assert!(desc(find("thread")).contains("archive"));
    assert!(
        actions(find("memory")).is_empty(),
        "no enum without read only"
    );
}

/// The launch scope's read only is the run's effective restriction too, not only the caps': a run whose scope
/// says read only (its caps do not) lists no seq tool that only writes, and the mixed tools list their read
/// actions alone — the same boundary `call_tool` draws at the call, which `served_names` shares for the notice.
#[tokio::test]
async fn a_launch_scope_marked_read_only_lists_like_the_caps_do() {
    let dir = tempfile::tempdir().unwrap();
    let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: true,
        on_its_own: false,
    };
    let thread = thread::ThreadServer::new(Arc::new(Mutex::new(store)), scope);
    let h = Arc::new(Hit {
        caps: Caps {
            // The caps say nothing of read only: the launch scope alone restricts this run.
            teammate: true,
            worktree: true,
            team: true,
            computer: true,
            ask_tools: true,
            ..Caps::default()
        },
        seen: Default::default(),
    });
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        h.clone(),
        Caller {
            run_id: "scoped".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    )
    .with_thread(thread);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let tools = c.list_all_tools().await.unwrap();
    let find = |name: &str| tools.iter().find(|t| t.name.as_ref() == name);
    for w in ["computer", "bot_create", "request_tools"] {
        assert!(find(w).is_none(), "{w} listed on a scope read only run");
    }
    // A mixed tool still lists, with its read descriptor alone.
    let team = find("team").unwrap_or_else(|| panic!("team not listed"));
    let enum_actions: Vec<String> = Value::Object((*team.input_schema).clone())
        .pointer("/properties/action/enum")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(enum_actions, ["who", "board"]);
    // The dispatch draws the same line the listing does.
    let (ok, text) = call(&c, "computer", json!({ "action": "screenshot" })).await;
    assert!(!ok && text.contains("only reads"), "computer: {text}");
    // And the notice's names agree (served_names is the same list).
    let names = served_names(0, DEFAULT_MAX_DEPTH, h.caps, Some(true));
    assert!(
        !names.iter().any(|n| n == "computer"),
        "served_names: {names:?}"
    );
}
