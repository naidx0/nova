//! The exact tool names a run lists at each depth and capability set. docs/CORE-API.md "Harness tool set" is the one
//! table of them: change both together.
use rmcp::model::ClientConfig;
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

struct Host(Caps);

#[async_trait::async_trait]
impl Harness for Host {
    async fn caps(&self, _: &Caller) -> Caps {
        self.0
    }
    async fn research(
        &self,
        caller: &Caller,
        method: &str,
        args: Value,
    ) -> Result<Value, HarnessError> {
        if caller.run_id == "offline" {
            return Err(HarnessError::Failed("No research host".into()));
        }
        Ok(serde_json::json!({"method":method,"args":args}))
    }
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Deny
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Ok("t".into())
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
}

#[tokio::test]
async fn research_tools_are_discoverable_and_fail_closed_without_a_host() {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(all())),
        Caller {
            run_id: "offline".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    for name in [
        "parallax_investigate",
        "parallax_investigate_git",
        "parallax_replay",
        "witness_distinguish",
        "witness_choose",
        "witness_verify",
    ] {
        let find = rmcp::model::CallToolRequestParams::new("find_tools").with_arguments(
            serde_json::json!({"query":name})
                .as_object()
                .unwrap()
                .clone(),
        );
        let found = c.call_tool(find).await.unwrap();
        assert!(
            found.content[0].as_text().unwrap().text.contains(name),
            "{name}"
        );
        let denied = c
            .call_tool(rmcp::model::CallToolRequestParams::new(name))
            .await
            .unwrap();
        assert_eq!(denied.is_error, Some(true));
    }
}

#[tokio::test]
async fn research_without_browser_routes_only_enabled_tools() {
    let (a, b) = tokio::io::duplex(1 << 16);
    let caps = Caps {
        research: true,
        ..Caps::default()
    };
    let server = HarnessServer::new(
        Arc::new(Host(caps)),
        Caller {
            run_id: "research".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let listed = c.list_all_tools().await.unwrap();
    assert!(listed.iter().any(|t| t.name == "find_tools"));
    let args = serde_json::json!({"cases":[[0,0,1,2]]});
    for name in ["witness_distinguish", "browser_open", "memory"] {
        let req = rmcp::model::CallToolRequestParams::new("use_tool").with_arguments(
            serde_json::json!({"name":name,"arguments":args})
                .as_object()
                .unwrap()
                .clone(),
        );
        let result = c.call_tool(req).await.unwrap();
        if name == "witness_distinguish" {
            let got: Value =
                serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
            assert_eq!(got, serde_json::json!({"method":name,"args":args}));
        } else {
            assert_eq!(result.is_error, Some(true));
        }
    }
}

async fn names(caps: Caps, depth: u32) -> Vec<String> {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(caps)),
        Caller {
            run_id: format!("set-d{depth}"),
            depth,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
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

fn all() -> Caps {
    Caps {
        ask_tools: false,
        browser: true,
        computer: true,
        teammate: true,
        worktree: true,
        dm: false,
        chats: true,
        team: false,
        brain: true,
        corpus: true,
        research: true,
        preview: true,
        routine: false,
        actions: true,
        read_only: false,
    }
}

async fn check(caps: Caps, depth: u32, want: &[&str]) {
    assert_eq!(names(caps, depth).await, want, "depth {depth} {caps:?}");
}

#[tokio::test]
async fn the_tool_names_per_depth_are_pinned() {
    let lean = [
        "artifact",
        "memory",
        "repo",
        "run_read",
        "run_search",
        "show",
    ];
    let lead = [
        "artifact",
        "await",
        "bot_create",
        "delegate",
        "handoff",
        "inbox",
        "memory",
        "repo",
        "run_read",
        "run_search",
        "show",
        "thread",
    ];
    check(Caps::default(), 0, &lead).await;
    check(Caps::default(), DEFAULT_MAX_DEPTH, &lean).await;

    let ask = Caps {
        ask_tools: true,
        ..Caps::default()
    };
    let mut asking = lead.to_vec();
    asking.push("request_tools");
    asking.sort();
    check(ask, 0, &asking).await;

    // Changed contract (lane C1): a run with a browser lists the toolsearch pair instead of the eight browser_*
    // tools, which stay callable through `use_tool`.
    check(
        all(),
        0,
        &[
            "artifact",
            "await",
            "bot_create",
            "chats",
            "computer",
            "corpus",
            "delegate",
            "find_tools",
            "handoff",
            "inbox",
            "memory",
            "query_user_brain",
            "repo",
            "run_read",
            "run_search",
            "show",
            "teammate_memory",
            "thread",
            "use_tool",
            "worktree",
        ],
    )
    .await;
    check(
        all(),
        1,
        &[
            "artifact",
            "await",
            "computer",
            "delegate",
            "find_tools",
            "handoff",
            "inbox",
            "memory",
            "repo",
            "run_read",
            "run_search",
            "show",
            "teammate_memory",
            "thread",
            "use_tool",
            "worktree",
        ],
    )
    .await;
    check(
        all(),
        DEFAULT_MAX_DEPTH,
        &[
            "artifact",
            "computer",
            "find_tools",
            "memory",
            "repo",
            "run_read",
            "run_search",
            "show",
            "teammate_memory",
            "use_tool",
        ],
    )
    .await;
    // Changed contract: a DM also lists the one work-start path, delegate + await.
    check(
        Caps { dm: true, ..all() },
        0,
        &["await", "delegate", "teammate_memory", "workspace"],
    )
    .await;
}

/// Ticket 1053: one MCP server per agent. `seq`, given the thread's scope, also serves every tool the old `sequence`
/// server had, each exactly once; its duplicates (`agent_spawn`, `agent_wait`) resolve to `seq`'s `delegate` and
/// `await`, and a thread tool still answers through `seq`.
#[tokio::test]
async fn seq_serves_the_former_sequence_tools_exactly_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: false,
    };
    let thread =
        seq_mcp::thread::ThreadServer::new(Arc::new(sequence_core::sync::Mutex::new(store)), scope);
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(all())),
        Caller {
            run_id: "one-mcp".into(),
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
    let once = |n: &str| names.iter().filter(|x| *x == n).count();
    for n in [
        "thread_read",
        "thread_post",
        "thread_child",
        "approval_ask",
        "memory_query",
        "tickets_create",
        "settings_read",
        "settings_change",
        "delegate",
        "await",
        "find_tools",
        "use_tool",
    ] {
        assert_eq!(once(n), 1, "{n} once in {names:?}");
    }
    for n in ["agent_spawn", "agent_wait"] {
        assert_eq!(once(n), 0, "{n} resolves to seq's own tool: {names:?}");
    }
    let r = c
        .call_tool(
            rmcp::model::CallToolRequestParams::new("thread_post").with_arguments(
                serde_json::json!({"text": "hi"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
}

#[tokio::test]
async fn a_standalone_thread_server_lists_reads_only_when_the_scope_is_read_only() {
    // `seqd mcp thread` on its own honors SEQUENCE_THREAD_READ_ONLY like the merged `seq` server (PR 1304 covered the
    // merged path; this is the standalone one).
    let dir = tempfile::tempdir().unwrap();
    let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only: true,
        on_its_own: false,
    };
    let thread =
        seq_mcp::thread::ThreadServer::new(Arc::new(sequence_core::sync::Mutex::new(store)), scope);
    let (a, b) = tokio::io::duplex(1 << 16);
    tokio::spawn(async move { thread.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let names: Vec<String> = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    // Contract change (agents' settings tools): settings_change is a write, settings_read a read.
    for n in [
        "agent_spawn",
        "thread_post",
        "thread_child",
        "approval_ask",
        "tickets_create",
        "settings_change",
    ] {
        assert!(!names.contains(&n.to_string()), "{n} listed in {names:?}");
    }
    for n in ["thread_read", "memory_query", "settings_read"] {
        assert!(names.contains(&n.to_string()), "{n} missing from {names:?}");
    }
    let r = c
        .call_tool(
            rmcp::model::CallToolRequestParams::new("thread_post").with_arguments(
                serde_json::json!({"text": "hi"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await;
    match r {
        Ok(r) => assert_eq!(r.is_error, Some(true), "{r:?}"),
        Err(e) => assert!(format!("{e:?}").contains("tool"), "{e:?}"),
    }
}

async fn names_in_thread(caps: Caps, read_only: bool) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
    let thread_id = store.create_thread("t", "claude", None).unwrap();
    let scope = sequence_core::threadtools::Scope {
        thread_id,
        pilot: "claude".into(),
        read_only,
        on_its_own: false,
    };
    let thread =
        seq_mcp::thread::ThreadServer::new(Arc::new(sequence_core::sync::Mutex::new(store)), scope);
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(caps)),
        Caller {
            run_id: format!("thr-ro{read_only}"),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    )
    .with_thread(thread);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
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

/// A read-only run (`SEQUENCE_THREAD_READ_ONLY`, an observer or a peer's read-only member) cannot write the thread,
/// so it lists only the reads. `tool_check` already refused these writes; the list now matches, and a call to one of
/// the hidden tools is refused in code the same way. `agent_spawn` is already unlisted and resolves to `delegate`,
/// whose own depth cap is unchanged.
#[tokio::test]
async fn a_read_only_thread_scope_lists_reads_only() {
    // Contract change (agents' settings tools): settings_change joins the writes, settings_read the reads.
    const WRITES: [&str; 5] = [
        "approval_ask",
        "settings_change",
        "tickets_create",
        "thread_child",
        "thread_post",
    ];
    const READS: [&str; 3] = ["memory_query", "settings_read", "thread_read"];

    let full = names_in_thread(all(), false).await;
    for n in WRITES.iter().chain(READS.iter()) {
        assert!(full.contains(&n.to_string()), "{n} listed for a writer");
    }

    let ro = names_in_thread(all(), true).await;
    for n in READS {
        assert!(ro.contains(&n.to_string()), "{n} still listed for a reader");
    }
    for n in WRITES {
        assert!(
            !ro.contains(&n.to_string()),
            "{n} hidden from a read-only run"
        );
    }

    let refused = {
        let dir = tempfile::tempdir().unwrap();
        let store = sequence_core::Store::open(dir.path().join("s.db")).unwrap();
        let thread_id = store.create_thread("t", "claude", None).unwrap();
        let scope = sequence_core::threadtools::Scope {
            thread_id,
            pilot: "claude".into(),
            read_only: true,
            on_its_own: false,
        };
        let thread = seq_mcp::thread::ThreadServer::new(
            Arc::new(sequence_core::sync::Mutex::new(store)),
            scope,
        );
        let (a, b) = tokio::io::duplex(1 << 16);
        let server = HarnessServer::new(
            Arc::new(Host(all())),
            Caller {
                run_id: "ro-call".into(),
                depth: 0,
            },
            DEFAULT_MAX_DEPTH,
        )
        .with_thread(thread);
        tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
        let c = C.serve(b).await.unwrap();
        c.call_tool(
            rmcp::model::CallToolRequestParams::new("thread_post").with_arguments(
                serde_json::json!({"text": "hi"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
    };
    let refused = refused.map(|r| r.is_error == Some(true)).unwrap_or(true);
    assert!(
        refused,
        "a read-only run's thread_post call is refused: {refused:?}"
    );
}

// ------------------------------------------------------------ repo (lane C)

/// The checkout these tests answer about: this crate's manifest dir two levels up (the worktree root), so
/// `commands` reads the real docs/commands.json and `affected` the real scripts/touched.mjs.
fn worktree_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

fn repo_args(action: &str, paths: Option<Vec<String>>) -> seq_mcp::repo::RepoArgs {
    seq_mcp::repo::RepoArgs {
        action: action.into(),
        paths,
    }
}

#[test]
fn repo_commands_answers_under_2kb() {
    let v = seq_mcp::repo::answer_at(&worktree_root(), &repo_args("commands", None)).unwrap();
    let s = v.to_string();
    assert!(
        s.len() <= seq_mcp::repo::ANSWER_MAX,
        "commands answer is {} B: {s}",
        s.len()
    );
    assert!(s.contains("cargo test --workspace"), "{s}");
    assert!(s.contains("cargo nextest run --workspace"), "{s}");
}

#[test]
fn repo_affected_lists_checks_for_a_path() {
    let v = seq_mcp::repo::answer_at(
        &worktree_root(),
        &repo_args("affected", Some(vec!["crates/seq-mcp/src/lib.rs".into()])),
    )
    .unwrap();
    let s = v.to_string();
    assert!(
        s.len() <= seq_mcp::repo::ANSWER_MAX,
        "affected answer is {} B: {s}",
        s.len()
    );
    for check in ["rust-crate", "clippy", "rust tests"] {
        assert!(s.contains(check), "{check} missing from: {s}");
    }
}

/// An action `repo` does not have is a tool error through the server, like a real call: never a guess, never a write.
#[tokio::test]
async fn unknown_action_is_refused() {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(all())),
        Caller {
            run_id: "repo-bogus".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let r = c
        .call_tool(
            rmcp::model::CallToolRequestParams::new("repo").with_arguments(
                serde_json::json!({"action": "bogus"})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_eq!(r.is_error, Some(true), "{r:?}");
    let text = r
        .content
        .first()
        .and_then(|c| c.as_text())
        .map(|t| t.text.clone())
        .unwrap_or_default();
    assert!(
        text.contains("commands") && text.contains("affected"),
        "{text}"
    );
    // Directly, the same refusal reaches a caller with no checkout above it.
    for bad in [
        repo_args("bogus", None),
        repo_args("affected", None),
        repo_args("affected", Some(vec!["../outside".into()])),
        repo_args("affected", Some(vec!["/etc/passwd".into()])),
    ] {
        assert!(
            seq_mcp::repo::answer_at(&worktree_root(), &bad).is_err(),
            "{bad:?}"
        );
    }
}

/// `repo` joined the always-listed tools: the pin moves 18 to 19, counted by
/// `the_harness_tool_count_is_the_most_a_run_lists` in src/lib.rs. Changed contract (lane BR1): the one `browser`
/// tool became eight `browser_*` tools, 19 to 26. Changed contract (lane C1): the eight `browser_*` tools defer
/// behind `find_tools` and `use_tool`, 26 to 20.
#[test]
fn tool_count_pin_updated() {
    assert_eq!(seq_mcp::TOOL_COUNT, 20);
}

/// The tool's cost on every `tools/list` (lane C budget: under 500 B of schema).
#[tokio::test]
async fn repo_tool_schema_stays_under_500b() {
    let listed = names(all(), 0).await;
    assert!(listed.contains(&"repo".to_string()), "{listed:?}");
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(all())),
        Caller {
            run_id: "repo-schema".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let tools = c.list_all_tools().await.unwrap();
    let t = tools.iter().find(|t| &*t.name == "repo").unwrap();
    let n = serde_json::to_string(t).unwrap().len();
    assert!(n < 500, "repo's tools/list entry is {n} B");
}

/// Lane C1c: `thread` read and `memory` search spend one result budget per call and name the `offset` that pages to
/// what was left out, so both schemas take it. A changed schema reopens stored sessions: the contract moves 2 to 3.
#[tokio::test]
async fn the_paged_reads_take_an_offset() {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(Host(all())),
        Caller {
            run_id: "paged-reads".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let tools = c.list_all_tools().await.unwrap();
    for name in ["thread", "memory"] {
        let t = tools.iter().find(|t| &*t.name == name).unwrap();
        let props = t.input_schema.get("properties").and_then(Value::as_object);
        assert!(
            props.is_some_and(|p| p.contains_key("offset")),
            "{name} takes an offset: {:?}",
            t.input_schema
        );
    }
    assert_eq!(HARNESS_CONTRACT_VERSION, 3);
}
