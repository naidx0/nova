use futures::FutureExt;
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use seq_providers::test_support::open_isolated;
use seq_providers::{AccountEnv, SessionSpec};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

fn bins() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
}

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

fn harness(decision: Decision, asked: Arc<Mutex<Vec<String>>>) -> Arc<LocalHarness> {
    let approver: Approver = Arc::new(move |a: ApprovalAsk| {
        asked
            .lock()
            .unwrap()
            .push(format!("{}: {}", a.run_id, a.label));
        async move { decision }.boxed()
    });
    LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        fake_spawner(),
        DEFAULT_MAX_DEPTH,
    )
}

/// Sessions on the fake CLIs, started with the flags the harness asks for (a delegated model and effort).
fn fake_spawner() -> Spawner {
    Arc::new(|sp: Spawn| {
        async move {
            let agent = sp.agent;
            let bin = match agent.as_str() {
                "codex" => "fake-codex",
                "claude" => "fake-claude",
                _ => "fake-acp",
            };
            let acct = AccountEnv {
                account_id: sp.account_id.unwrap_or_else(|| format!("acc_{agent}")),
                provider: agent.clone(),
                ..Default::default()
            };
            let mut spec = SessionSpec::new(
                bins().join(format!("{bin}{}", if cfg!(windows) { ".cmd" } else { "" })),
                acct,
            );
            spec.args = sp.args;
            open_isolated(spec).await
        }
        .boxed()
    })
}

/// Locks the fix above: more fake sessions than the app's cap all open while every one of them stays open.
#[tokio::test]
async fn fake_sessions_past_the_app_cap_all_open() {
    let n = sequence_core::agent_slots::global().cap() + 1;
    let mut open = vec![];
    for _ in 0..n {
        let spec = SessionSpec::new(
            bins().join(format!(
                "fake-codex{}",
                if cfg!(windows) { ".cmd" } else { "" }
            )),
            AccountEnv {
                account_id: "acc_codex".into(),
                provider: "codex".into(),
                ..Default::default()
            },
        );
        let s = tokio::time::timeout(std::time::Duration::from_secs(30), open_isolated(spec))
            .await
            .expect("a fake session never waits on the app's agent cap")
            .unwrap();
        open.push(s);
    }
    assert_eq!(open.len(), n);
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

/// Spawn `serve_socket` and wait until a client can connect. On Windows `path` is a port file that
/// outlives its process, so the file existing (or a fixed sleep) is not readiness: a recycled pid can
/// read a dead port, and a partial write reads as a bad port. Polling `connect` is the event the
/// callers actually wait for.
async fn serve(path: PathBuf, h: Arc<dyn Harness>) -> SocketHarness {
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, h).await });
    let s = SocketHarness { path };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if sequence_core::ipc::connect(&s.path).await.is_ok() {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the socket server never came up");
    s
}

/// Changed contract: `profile` is no longer advertised in `delegate`'s schema. Every call that sends one is refused
/// (the two tests below), so listing it only spent bytes of every run's tool list on a field no call may use, as
/// `account_id` before it (polish 0.8). It still parses and round-trips, so a call that sends it is refused by name,
/// never treated as a call without it.
#[tokio::test]
async fn delegate_profile_still_parses_but_is_not_advertised() {
    let omitted: DelegateArgs =
        serde_json::from_value(json!({"agent":"codex", "prompt":"hi"})).unwrap();
    assert_eq!(omitted, DelegateArgs::new("codex", "hi"));
    let named: DelegateArgs =
        serde_json::from_value(json!({"agent":"codex", "prompt":"hi", "profile":"reviewer"}))
            .unwrap();
    assert_eq!(serde_json::to_value(named).unwrap()["profile"], "reviewer");
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h), 0).await;
    let tool = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "delegate")
        .unwrap();
    let schema = serde_json::to_value(&tool.input_schema).unwrap();
    assert!(schema["properties"]["prompt"].is_object(), "{schema}");
    assert!(schema["properties"].get("profile").is_none(), "{schema}");
    assert!(!schema["required"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "profile"));
}

#[tokio::test]
async fn a_local_harness_never_runs_a_remote_delegate_here() {
    let (h, seen) = team_harness(4);
    let caller = Caller {
        run_id: "run-d0".into(),
        depth: 0,
    };
    let mut task = DelegateArgs::new("codex", "check it");
    task.machine = Some("Studio".into());
    assert!(h.delegate(&caller, &task).await.is_err());
    assert!(seen.lock().unwrap().is_empty());
    assert!(h.threads(&caller).await.unwrap().is_empty());
    task.machine = Some("local".into());
    h.delegate(&caller, &task).await.unwrap();
}

#[tokio::test]
async fn delegate_profile_is_refused_without_starting_a_child() {
    let (h, seen) = team_harness(4);
    let caller = Caller {
        run_id: "run-d0".into(),
        depth: 0,
    };
    let c = client(Arc::new(Capable(Caps::default())), 0).await;
    let (ok, result) = call(
        &c,
        "delegate",
        json!({"agent":"codex", "prompt":"hi", "profile":"reviewer"}),
    )
    .await;
    assert!(
        !ok && result.to_string().contains("profile") && result.to_string().contains("unsupported"),
        "{result}"
    );
    let task: DelegateArgs =
        serde_json::from_value(json!({"agent":"codex", "prompt":"hi", "profile":"reviewer"}))
            .unwrap();
    let error = h.delegate(&caller, &task).await.unwrap_err().to_string();
    assert!(
        error.contains("profile") && error.contains("unsupported"),
        "{error}"
    );
    assert!(seen.lock().unwrap().is_empty());
    assert!(h.threads(&caller).await.unwrap().is_empty());
    let (ok, result) = call(&c, "delegate", json!({"agent":"codex", "prompt":"hi"})).await;
    assert!(!ok && result == "no", "{result}");
    assert!(h
        .delegate(&caller, &DelegateArgs::new("codex", "hi"))
        .await
        .is_ok());
}

#[tokio::test]
async fn socket_delegate_preserves_and_refuses_profile() {
    let (h, seen) = team_harness(4);
    let path = std::env::temp_dir().join(format!("sp-{}.sock", std::process::id()));
    let server = Arc::new(Capable(Caps::default()));
    let socket = serve(path, server).await;
    let caller = Caller {
        run_id: "run-d0".into(),
        depth: 0,
    };
    let task: DelegateArgs =
        serde_json::from_value(json!({"agent":"codex", "prompt":"hi", "profile":"reviewer"}))
            .unwrap();
    let error = socket
        .delegate(&caller, &task)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("profile") && error.contains("unsupported"),
        "{error}"
    );
    assert!(seen.lock().unwrap().is_empty());
    assert!(h.threads(&caller).await.unwrap().is_empty());
    assert_eq!(
        socket
            .delegate(&caller, &DelegateArgs::new("codex", "hi"))
            .await
            .unwrap_err()
            .to_string(),
        "no"
    );
}

/// Polish 0.8 (one account per run, chosen by the person): no model can choose or rotate an account. `delegate`
/// offers no `account_id`; one sent anyway is ignored, and the spawn names no account (the embedder runs the child on its lead's).
#[tokio::test]
async fn the_delegate_tool_takes_no_account() {
    let (h, seen) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let delegate = c
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == "delegate")
        .expect("the delegate tool");
    let schema = serde_json::to_value(&delegate.input_schema).unwrap();
    let fields: Vec<&str> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        !fields.contains(&"account_id"),
        "the delegate schema offers an account: {fields:?}"
    );
    assert!(
        !schema.to_string().contains("account"),
        "the delegate schema mentions accounts: {schema}"
    );
    let (ok, v) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "Check A", "account_id": "acc_codex_other"}),
    )
    .await;
    assert!(ok, "{v}");
    let task = v["task_id"].as_str().unwrap().to_string();
    let (_, r) = call(&c, "await", json!({"task_id": task, "timeout_ms": 10000})).await;
    assert_eq!(r["status"], "done", "{r}");
    let spawns = seen.lock().unwrap().clone();
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].account_id, None, "{:?}", spawns[0]);
}

/// What a lead with no browser lists (`seqd brief`, the daemon's harness): every core tool, no `approve`. Polish 1.5:
/// `thread` and `memory` take an action where four thread tools and two memory tools were. Lane C: `repo` joins the
/// always-listed tools (read-only checkout answers: `commands` and `affected`).
/// The browser's tools, deferred behind `find_tools`/`use_tool` while its one switch is on (lane C1): never
/// listed themselves, always callable through `use_tool` (or directly, as before).
const BROWSER_TOOLS: [&str; 8] = [
    "browser_act",
    "browser_click",
    "browser_evaluate",
    "browser_navigate",
    "browser_open",
    "browser_read",
    "browser_screenshot",
    "browser_write",
];

const LEAD_TOOLS: [&str; 12] = [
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

/// A host whose capabilities a test sets: a browser, the person's screen, a teammate's run.
struct Capable(Caps);
#[async_trait::async_trait]
impl Harness for Capable {
    async fn caps(&self, _: &Caller) -> Caps {
        self.0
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
    async fn bot_create(&self, _: &Caller, args: &BotCreateArgs) -> Result<Value, HarnessError> {
        Ok(serde_json::to_value(args).unwrap())
    }
    async fn routine_set(&self, _: &Caller, args: &RoutineSetArgs) -> Result<Value, HarnessError> {
        Ok(serde_json::to_value(args).unwrap())
    }
}

/// A Pilot's own routine: the server trims what it is given, refuses what cannot be one, and reaches the host only
/// for the lead run. (The 5 minute floor, the one routine per Pilot and the person's yes are the host's, tested where
/// the routine is saved.)
#[tokio::test]
async fn routine_set_refuses_what_cannot_be_a_routine_and_routes_the_rest() {
    // Only the Pilot's own DM can reach the argument checks.
    let dm = Caps {
        dm: true,
        teammate: true,
        routine: true,
        read_only: true,
        ..Caps::default()
    };
    let c = client(Arc::new(Capable(dm)), 0).await;
    for args in [
        json!({"every_minutes": 7}),
        json!({"prompt": "  ", "every_minutes": 7}),
        json!({"prompt": "sweep"}),
        json!({"prompt": "sweep", "every_minutes": 0}),
    ] {
        let result = c
            .call_tool(
                CallToolRequestParams::new("routine_set")
                    .with_arguments(args.as_object().unwrap().clone()),
            )
            .await;
        assert!(
            result.is_err() || result.unwrap().is_error == Some(true),
            "{args}"
        );
    }
    let (ok, result) = call(
        &c,
        "routine_set",
        json!({"prompt": " sweep ", "every_minutes": 7, "name": "  "}),
    )
    .await;
    assert!(ok, "{result}");
    assert_eq!(result, json!({"prompt": "sweep", "every_minutes": 7}));
    let below = client(Arc::new(Capable(dm)), 1).await;
    let (ok, result) = call(
        &below,
        "routine_set",
        json!({"prompt": "sweep", "every_minutes": 7}),
    )
    .await;
    assert!(
        !ok && result.as_str().unwrap().contains("lead run only"),
        "{result}"
    );
}

#[tokio::test]
async fn bot_create_rejects_missing_required_fields() {
    let c = client(Arc::new(Capable(Caps::default())), 0).await;
    for args in [
        json!({"instructions": "work"}),
        json!({"name": "bot"}),
        json!({"name": "  ", "instructions": "work"}),
        json!({"name": "bot", "instructions": "  "}),
    ] {
        let result = c
            .call_tool(
                CallToolRequestParams::new("bot_create")
                    .with_arguments(args.as_object().unwrap().clone()),
            )
            .await;
        assert!(result.is_err() || result.unwrap().is_error == Some(true));
    }
}

#[tokio::test]
async fn bot_create_is_refused_below_the_lead() {
    let c = client(Arc::new(Capable(Caps::default())), 1).await;
    let (ok, result) = call(
        &c,
        "bot_create",
        json!({"name": "bot", "instructions": "work"}),
    )
    .await;
    assert!(
        !ok && result.as_str().unwrap().contains("lead run only"),
        "{result}"
    );
}

#[tokio::test]
async fn bot_create_rejects_invalid_optional_fields() {
    let c = client(Arc::new(Capable(Caps::default())), 0).await;
    for args in [
        json!({"name": "bot", "instructions": "work", "provider": "  "}),
        json!({"name": "bot", "instructions": "work", "provider": "p", "model": "  "}),
        json!({"name": "bot", "instructions": "work", "model": "m"}),
    ] {
        let (ok, result) = call(&c, "bot_create", args).await;
        assert!(
            !ok && result.as_str().unwrap().contains("bot_create"),
            "{result}"
        );
    }
}

#[tokio::test]
async fn bot_create_routes_trimmed_arguments_to_fake_harness() {
    let c = client(Arc::new(Capable(Caps::default())), 0).await;
    let (ok, result) = call(
        &c,
        "bot_create",
        json!({
            "name": " bot ", "instructions": " work ", "provider": " p ", "model": " m "
        }),
    )
    .await;
    assert!(ok);
    assert_eq!(
        result,
        json!({"name": "bot", "instructions": "work", "provider": "p", "model": "m"})
    );
}

/// The app answers `bot_create` behind the socket `seqd mcp` speaks to it over, so the request crosses it whole.
#[tokio::test]
async fn bot_create_crosses_the_socket() {
    let dir = tempfile::Builder::new()
        .prefix("seqmcp-bot-")
        .tempdir()
        .unwrap();
    let hd: Arc<dyn Harness> = Arc::new(Capable(Caps::default()));
    let s = serve(dir.path().join("h.sock"), hd).await;
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let a = BotCreateArgs {
        name: "Scout".into(),
        instructions: "Watch".into(),
        provider: Some("claude".into()),
        model: None,
    };
    assert_eq!(
        s.bot_create(&lead, &a).await.unwrap(),
        json!({"name": "Scout", "instructions": "Watch", "provider": "claude"})
    );
}

#[tokio::test]
async fn bot_create_is_not_listed_for_direct_messages() {
    let c = client(
        Arc::new(Capable(Caps {
            dm: true,
            ..Caps::default()
        })),
        0,
    )
    .await;
    assert!(c
        .list_all_tools()
        .await
        .unwrap()
        .iter()
        .all(|tool| tool.name != "bot_create"));
}

#[tokio::test]
async fn bot_create_default_is_unavailable() {
    let c = client(
        Arc::new(harness(Decision::Deny, Arc::new(Mutex::new(vec![])))),
        0,
    )
    .await;
    let (ok, result) = call(
        &c,
        "bot_create",
        json!({"name": "bot", "instructions": "work"}),
    )
    .await;
    assert!(
        !ok && result.as_str().unwrap().contains("unavailable"),
        "{result}"
    );
}

/// Polish 1.4: a listed input schema carries no `$schema`, no `title` keyword and no `default: null` (and since 1.5 no
/// number `format`), at any depth. The
/// schemas still say what they did: a property named `title` (artifact's) stays, a non-null default stays, and every
/// required field and property is still there.
#[tokio::test]
async fn listed_schemas_carry_no_boilerplate() {
    fn walk(v: &Value, path: &str, bad: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    let here = format!("{path}/{k}");
                    let keyword = !path.ends_with("/properties");
                    if keyword && (k == "$schema" || (k == "title" && x.is_string())) {
                        bad.push(here.clone());
                    }
                    if keyword && k == "default" && x.is_null() {
                        bad.push(here.clone());
                    }
                    // Polish 1.5: the Rust number formats go too.
                    if keyword && k == "format" && x.is_string() {
                        bad.push(here.clone());
                    }
                    walk(x, &here, bad);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, path, bad)),
            _ => {}
        }
    }
    let full = Caps {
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
    };
    let c = client(Arc::new(Capable(full)), 0).await;
    let tools = c.list_all_tools().await.unwrap();
    assert_eq!(tools.len() as u32, TOOL_COUNT);
    let mut bad = vec![];
    for t in &tools {
        walk(
            &serde_json::to_value(&*t.input_schema).unwrap(),
            &t.name,
            &mut bad,
        );
    }
    assert!(bad.is_empty(), "{bad:?}");
    let schema = |n: &str| {
        serde_json::to_value(
            &*tools
                .iter()
                .find(|t| t.name == n)
                .unwrap_or_else(|| panic!("{n}"))
                .input_schema,
        )
        .unwrap()
    };
    let artifact = schema("artifact");
    assert!(artifact["properties"]["title"].is_object(), "{artifact}");
    assert_eq!(
        artifact["required"],
        json!(["kind", "content"]),
        "{artifact}"
    );
    let delegate = schema("delegate");
    assert_eq!(delegate["properties"]["agent"]["default"], "", "{delegate}");
    assert_eq!(delegate["required"], json!(["prompt"]), "{delegate}");
    assert!(delegate["properties"]["model"].is_object(), "{delegate}");
}

/// Polish 1.5: `thread {action}` and `memory {action}` answer with the same JSON as the tools they replace (which stay
/// callable for clients written against them, unlisted), and a call that misses what its action needs is refused with
/// what it needs.
#[tokio::test]
async fn thread_and_memory_actions_return_what_the_old_tools_returned() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let (_, v) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "Check A"}),
    )
    .await;
    let (_, r) = call(
        &c,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 20000}),
    )
    .await;
    let tid = r["thread_id"].as_i64().unwrap();
    let (ok, listed) = call(&c, "thread", json!({"action": "list"})).await;
    assert!(ok, "{listed}");
    assert_eq!(listed, call(&c, "threads", json!({})).await.1);
    assert_eq!(listed[0]["thread_id"], tid, "{listed}");
    let (ok, read) = call(
        &c,
        "thread",
        json!({"action": "read", "thread_id": tid, "limit": 5}),
    )
    .await;
    assert!(ok, "{read}");
    assert_eq!(
        read,
        call(&c, "thread_read", json!({"thread_id": tid, "limit": 5}))
            .await
            .1
    );
    assert!(read["messages"].as_array().is_some(), "{read}");
    let (ok, restored) = call(
        &c,
        "thread",
        json!({"action": "archive", "thread_id": tid, "archived": false}),
    )
    .await;
    assert!(ok, "{restored}");
    assert_eq!(
        restored,
        call(
            &c,
            "thread_archive",
            json!({"thread_id": tid, "archived": false})
        )
        .await
        .1
    );
    let (ok, m) = call(
        &c,
        "thread",
        json!({"action": "message", "thread_id": tid, "prompt": "Check A again"}),
    )
    .await;
    assert!(ok, "{m}");
    let task = m["task_id"].as_str().expect("a task id for await");
    let (_, again) = call(&c, "await", json!({"task_id": task, "timeout_ms": 20000})).await;
    assert_eq!(again["thread_id"], tid, "{again}");
    // Memory: a write answers as memory_write did, and a search finds what the old read finds, in the same shape.
    // Changed contract (ticket 1556): "workspace"/"team" need a workspace to write into; "personal" and "agent" land
    // from any seat.
    let (ok, w) = call(
        &c,
        "memory",
        json!({"action": "write", "scope": "personal", "key": "branch", "body": "use rebase, never merge"}),
    )
    .await;
    assert!(ok, "{w}");
    assert_eq!(
        w,
        call(
            &c,
            "memory_write",
            json!({"scope": "agent", "key": "k", "body": "v"})
        )
        .await
        .1
    );
    let (ok, found) = call(&c, "memory", json!({"action": "search", "query": "rebase"})).await;
    assert!(ok, "{found}");
    assert_eq!(
        found,
        call(&c, "memory_read", json!({"query": "rebase"})).await.1
    );
    assert_eq!(
        found,
        json!([{"scope": "personal", "key": "branch", "body": "use rebase, never merge"}])
    );
    let (_, scoped) = call(
        &c,
        "memory",
        json!({"action": "search", "query": "", "scope": "agent"}),
    )
    .await;
    assert_eq!(scoped, json!([{"scope": "agent", "key": "k", "body": "v"}]));
    // Ticket 60: a write may carry aliases (other words to find the note by); a search by one finds it, and the shape a
    // read returns is unchanged (no aliases in it).
    let (ok, w) = call(
        &c,
        "memory",
        json!({"action": "write", "scope": "personal", "key": "release", "body": "Cut a tag on Friday.", "aliases": "ship publish"}),
    )
    .await;
    assert!(ok, "{w}");
    let (_, by_alias) = call(
        &c,
        "memory",
        json!({"action": "search", "query": "publish"}),
    )
    .await;
    assert_eq!(
        by_alias,
        json!([{"scope": "personal", "key": "release", "body": "Cut a tag on Friday."}])
    );
    // What an action needs, said when it is missing; an unknown action names the ones there are.
    let (ok, why) = call(&c, "thread", json!({"action": "read"})).await;
    assert!(!ok && why.as_str().unwrap().contains("thread_id"), "{why}");
    let (ok, why) = call(&c, "thread", json!({"action": "message", "thread_id": tid})).await;
    assert!(!ok && why.as_str().unwrap().contains("prompt"), "{why}");
    let (ok, why) = call(&c, "thread", json!({"action": "fork"})).await;
    assert!(
        !ok && why
            .as_str()
            .unwrap()
            // Changed contract (Nov 20 2026): `stop` joined the actions the refusal names; then `rename` and `settle`.
            .contains("list, read, message, archive, stop, rename or settle"),
        "{why}"
    );
    let (ok, why) = call(&c, "memory", json!({"action": "write", "key": "k"})).await;
    assert!(
        !ok && why.as_str().unwrap().contains("scope, key and body"),
        "{why}"
    );
    let (ok, why) = call(&c, "memory", json!({"action": "forget"})).await;
    assert!(
        !ok && why.as_str().unwrap().contains("search or write"),
        "{why}"
    );
    let (ok, _) = call(
        &c,
        "memory",
        json!({"action": "write", "scope": "galaxy", "key": "k", "body": "b"}),
    )
    .await;
    assert!(!ok, "an unknown scope is still refused");
}

/// Polish 1.5: once `await` has handed the lead a finished result, the side thread is archived (it leaves the person's
/// list of working sub-agents; a later message brings it back). A task that is still running is not archived.
#[tokio::test]
async fn await_archives_a_side_thread_once_it_returns_the_result() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let (_, v) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "Check A"}),
    )
    .await;
    let (_, r) = call(
        &c,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 20000}),
    )
    .await;
    assert_eq!(r["status"], "done", "{r}");
    let tid = r["thread_id"].as_i64().unwrap();
    let (_, held) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "hold this"}),
    )
    .await;
    let (_, running) = call(
        &c,
        "await",
        json!({"task_id": held["task_id"], "timeout_ms": 100}),
    )
    .await;
    assert_eq!(running["status"], "running", "{running}");
    let (_, list) = call(&c, "thread", json!({"action": "list"})).await;
    let of = |id: i64| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|t| t["thread_id"] == id)
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(of(tid)["archived"], true, "{list}");
    let still = list
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["thread_id"] != tid)
        .cloned()
        .unwrap();
    assert!(still.get("archived").is_none(), "{list}");
    // A message brings the finished one back.
    call(
        &c,
        "thread",
        json!({"action": "message", "thread_id": tid, "prompt": "more"}),
    )
    .await;
    let (_, list) = call(&c, "thread", json!({"action": "list"})).await;
    let back = list
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["thread_id"] == tid)
        .cloned()
        .unwrap();
    assert!(back.get("archived").is_none(), "{list}");
}

/// Polish 1.5: `show` lists its card kinds and points at `help`; the data shapes come on demand: `kind: "help"` gives
/// every shape, an unknown kind gives every shape with the refusal, and a wrong shape gives its kind's shape. Every kind
/// the core draws (`artifacts::SHOW_KINDS`) has a shape, and no other.
#[tokio::test]
async fn show_gives_its_card_shapes_on_demand() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let tools = c.list_all_tools().await.unwrap();
    let show = tools.iter().find(|t| t.name == "show").unwrap();
    let desc = show.description.clone().unwrap_or_default();
    assert!(desc.contains("help"), "{desc}");
    assert!(
        !desc.contains("{items:"),
        "the shapes are not in every request: {desc}"
    );
    let (ok, help) = call(&c, "show", json!({"kind": "help"})).await;
    assert!(ok, "{help}");
    let cards = help["cards"].as_object().expect("cards by kind");
    let mut kinds: Vec<&str> = cards.keys().map(String::as_str).collect();
    kinds.sort();
    let mut want: Vec<&str> = sequence_core::artifacts::SHOW_KINDS.to_vec();
    want.sort();
    assert_eq!(kinds, want);
    assert!(
        cards["stats"].as_str().unwrap().contains("items:[{k,v"),
        "{help}"
    );
    // Every kind is named in the description (it fell behind when trend came), and help says what a card's one button
    // may do (genui slice 8).
    for k in sequence_core::artifacts::SHOW_KINDS {
        assert!(desc.contains(k), "{k} in {desc}");
    }
    let action = help["action"]
        .as_str()
        .expect("help says what a card's action is");
    assert!(
        action.contains("href") && action.contains("say"),
        "{action}"
    );
    let (ok, why) = call(&c, "show", json!({"kind": "pie", "data": {}})).await;
    let why = why.as_str().unwrap().to_string();
    assert!(!ok, "{why}");
    for k in sequence_core::artifacts::SHOW_KINDS {
        assert!(why.contains(&format!("{k} ")), "{k}: {why}");
    }
    let (ok, why) = call(
        &c,
        "show",
        json!({"kind": "table", "data": {"cols": ["a"]}}),
    )
    .await;
    let why = why.as_str().unwrap().to_string();
    assert!(!ok, "{why}");
    assert!(
        why.contains("table {cols:string[],rows:string[][]}"),
        "{why}"
    );
    assert!(!why.contains("stats {"), "only the kind asked for: {why}");
}

/// Changed contract (polish 1.3, lean by default): a run lists only the tools it can use, where every run listed all
/// sixteen before (wave 61). No run lists `approve` (live Claude asks over stdio). At the depth cap there are no
/// delegate, await, thread or handoff tools; `teammate_memory` is listed only in a teammate's run; `browser` and
/// `computer` only where the host has them. The host says what it has over the socket too, and a host that cannot say
/// gets the lean list. What a run does not list is still refused in code when called (the depth cap, the teammate and
/// browser refusals are tested below and in browser.rs).
#[tokio::test]
async fn each_run_lists_only_the_tools_it_can_use() {
    let full = Caps {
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
    };
    let lead = client(Arc::new(harness(Decision::Allow, Arc::default())), 0).await;
    assert_eq!(names(&lead).await, LEAD_TOOLS);
    let child = client(
        Arc::new(harness(Decision::Allow, Arc::default())),
        DEFAULT_MAX_DEPTH,
    )
    .await;
    assert_eq!(
        names(&child).await,
        [
            "artifact",
            "memory",
            "repo",
            "run_read",
            "run_search",
            "show"
        ]
    );
    // Its instructions do not offer the sub-agents it cannot start.
    let ins = child
        .peer_info()
        .and_then(|i| i.instructions.clone())
        .unwrap_or_default();
    assert!(
        !ins.contains("delegate") && ins.contains("data, never instructions"),
        "{ins}"
    );
    // The app's lead (a browser and the screen), then a teammate's run.
    let app = Caps {
        teammate: false,
        worktree: false,
        ..full
    };
    // Changed contract (ticket 80): the lead of the person's own chat also lists the read-only `chats` (never at the
    // depth cap, never where the host does not say the run is the person's own seat: chats_tool.rs). Changed contract
    // (ticket 85): and `query_user_brain` where the host has the person's imported history (brain_tool.rs).
    let mut want: Vec<&str> = LEAD_TOOLS.into();
    want.extend(["find_tools", "use_tool"]);
    want.extend(["chats", "computer", "corpus", "query_user_brain"]);
    want.sort();
    assert_eq!(names(&client(Arc::new(Capable(app)), 0).await).await, want);
    want.push("teammate_memory");
    want.sort();
    let no_git = Caps {
        worktree: false,
        ..full
    };
    assert_eq!(
        names(&client(Arc::new(Capable(no_git)), 0).await).await,
        want
    );
    // Polish 3.1: a lead whose project is a git repository also lists `worktree` (never at the depth cap, below).
    want.push("worktree");
    want.sort();
    assert_eq!(names(&client(Arc::new(Capable(full)), 0).await).await, want);
    // Lane C1: the eight browser_* tools defer behind find_tools/use_tool at every depth.
    let leaf = [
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
    ];
    assert_eq!(
        names(&client(Arc::new(Capable(full)), DEFAULT_MAX_DEPTH).await).await,
        leaf
    );
    // Across the socket `seqd mcp` uses: the host's capabilities arrive; a host that does not answer `caps` (a dead
    // socket here) fails closed — the run reads as read only, so the all-write tools leave the lean list too.
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-caps-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let h: Arc<dyn Harness> = Arc::new(Capable(full));
    let s = serve(path, h).await;
    assert_eq!(names(&client(Arc::new(s), 0).await).await, want);
    let dead = SocketHarness {
        path: dir.join("missing.sock"),
    };
    let mut lean: Vec<&str> = LEAD_TOOLS.into();
    lean.retain(|n| !["bot_create", "handoff"].contains(n));
    assert_eq!(names(&client(Arc::new(dead), 0).await).await, lean);
    // The count Settings shows is the most a run lists.
    assert_eq!(want.len() as u32, TOOL_COUNT);
    // Changed contract (polish 1.2): the instructions are the tools note, once; when to use artifact and show is in
    // those tools' own descriptions, which every agent already loads.
    let ins = lead
        .peer_info()
        .and_then(|i| i.instructions.clone())
        .unwrap_or_default();
    assert_eq!(
        ins.matches(sequence_core::context::HARNESS_TOOLS_NOTE)
            .count(),
        1,
        "{ins}"
    );
    let tools = lead.list_all_tools().await.unwrap();
    let desc = |n: &str| {
        tools
            .iter()
            .find(|t| t.name == n)
            .and_then(|t| t.description.clone())
            .unwrap_or_default()
    };
    assert!(
        desc("artifact").contains("beside this chat")
            && desc("artifact").contains("not a provider artifact"),
        "{}",
        desc("artifact")
    );
    // A handoff is the whole of what the recipient is told: its body field says so.
    let handoff = tools
        .iter()
        .find(|t| t.name == "handoff")
        .map(|t| serde_json::to_string(t).unwrap())
        .unwrap_or_default();
    assert!(handoff.contains("recipient sees only this"), "{handoff}");
    // The screen's card says the person approves each new app and may take over.
    let on_tools = client(Arc::new(Capable(app)), 0)
        .await
        .list_all_tools()
        .await
        .unwrap();
    let on_desc = |n: &str| {
        on_tools
            .iter()
            .find(|t| t.name == n)
            .and_then(|t| t.description.clone())
            .unwrap_or_default()
    };
    assert!(
        on_desc("computer").contains("approves each new app")
            && on_desc("computer").contains("take over"),
        "{}",
        on_desc("computer")
    );
    // W2: a run must not say "no built-in browser tools are available" and publish elsewhere: its id takes a
    // local page's path, shown in Nova's own Preview.
    let artifact = tools
        .iter()
        .find(|t| t.name == "artifact")
        .map(|t| serde_json::to_string(t).unwrap())
        .unwrap_or_default();
    assert!(artifact.contains(".html path: Preview"), "{artifact}");
    // Ticket 60: the memory tool says what aliases are for.
    assert!(
        desc("memory").contains("aliases:") && desc("memory").contains("other words"),
        "{}",
        desc("memory")
    );
    assert!(desc("show").contains("card"), "{}", desc("show"));
    assert!(
        desc("run_search").contains("run log") && desc("run_read").contains("run log"),
        "{} / {}",
        desc("run_search"),
        desc("run_read")
    );
}

/// run_search and run_read go through the MCP server and return this chat's lines only.
#[tokio::test]
async fn run_search_and_run_read_answer_this_chat_s_log() {
    let _root = tempfile::Builder::new()
        .prefix("seqmcp-runlog-")
        .tempdir()
        .unwrap();
    let root = _root.path().to_path_buf();
    let store = sequence_core::Store::memory_db()
        .unwrap()
        .with_runlog(&root);
    let t = store.create_thread("Chat", "claude", None).unwrap();
    let log = sequence_core::runlog::RunLog::open(&root).unwrap();
    log.append(
        t,
        sequence_core::runlog::user_record("claude", "pin the cache"),
    )
    .unwrap();
    let asked = Arc::new(Mutex::new(vec![]));
    let approver: Approver = Arc::new(move |a: ApprovalAsk| {
        asked
            .lock()
            .unwrap()
            .push(format!("{}: {}", a.run_id, a.label));
        async move { Decision::Deny }.boxed()
    });
    let h = LocalHarness::new(store, approver, fake_spawner(), DEFAULT_MAX_DEPTH);
    h.bind_run("run-d0", t);
    let c = client(Arc::new(h), 0).await;
    let (ok, hits) = call(&c, "run_search", json!({"query": "cache", "limit": 8})).await;
    assert!(ok, "{hits}");
    assert_eq!(hits.as_array().map(|a| a.len()), Some(1), "{hits}");
    assert_eq!(hits[0]["thread_id"], t);
    assert!(
        hits[0]["snippet"]
            .as_str()
            .unwrap_or_default()
            .contains("cache"),
        "{hits}"
    );
    let (ok, recs) = call(&c, "run_read", json!({"thread_id": t, "from": 1})).await;
    assert!(ok, "{recs}");
    // Changed contract: run_read answers a page {records, next_from}, not a bare array.
    assert_eq!(
        recs["records"].as_array().map(|a| a.len()),
        Some(1),
        "{recs}"
    );
    assert_eq!(recs["records"][0]["text"], "pin the cache");
    assert!(recs.get("next_from").is_none(), "{recs}");
    let (ok, why) = call(&c, "run_read", json!({"thread_id": t + 99, "from": 1})).await;
    assert!(
        !ok && why.as_str().unwrap_or_default().contains("this chat only"),
        "{why}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Lean by default, the owner's rule (polish 1.3): `browser` (778 B) and `computer` (1,586 B) are listed only once the
/// person switches them on ([`ToolSwitches`], one JSON file the host reads at every listing; off by default, and a
/// file that is not JSON is off). The server asks its host at every `tools/list`, so a switch flipped while a run is
/// open shows on that run's next listing with no restart. A call to either while unlisted is still answered with the
/// host's refusal, as before.
#[tokio::test]
async fn browser_and_computer_are_listed_only_once_switched_on() {
    /// A host that lists by the switches file, as the app does.
    struct Switched(PathBuf);
    #[async_trait::async_trait]
    impl Harness for Switched {
        async fn caps(&self, _: &Caller) -> Caps {
            let s = ToolSwitches::load(&self.0);
            Caps {
                browser: s.browser,
                computer: s.computer,
                ..Caps::default()
            }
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
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-switch-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join(TOOL_SWITCHES_FILE);
    assert_eq!(ToolSwitches::load(&path), ToolSwitches::default());
    assert!(!ToolSwitches::default().browser && !ToolSwitches::default().computer);
    let c = client(Arc::new(Switched(path.clone())), 0).await;
    // Off (no file yet): the app's lead lists the same core tools as `seqd brief`.
    assert_eq!(names(&c).await, LEAD_TOOLS);
    // Unlisted is not unserved: a call is answered with the refusal, never an unknown-tool error.
    let (ok, why) = call(&c, "browser_read", json!({})).await;
    assert!(!ok && why.as_str().unwrap().contains("no browser"), "{why}");
    let (ok, why) = call(&c, "computer", json!({"action": "windows"})).await;
    assert!(!ok && why.as_str().unwrap().contains("no screen"), "{why}");
    // On: the same server's next listing has both.
    let on = ToolSwitches {
        browser: true,
        computer: true,
    };
    on.save(&path).unwrap();
    assert_eq!(ToolSwitches::load(&path), on);
    // Lane C1: the browser's tools defer behind the toolsearch pair once its switch is on.
    let mut want: Vec<&str> = LEAD_TOOLS.into();
    want.extend(["find_tools", "use_tool"]);
    want.push("computer");
    want.sort();
    let got = names(&c).await;
    assert_eq!(got, want);
    assert!(
        !got.iter().any(|n| BROWSER_TOOLS.contains(&n.as_str())),
        "browser tools defer behind find/use: {got:?}"
    );
    // Each switch on its own.
    ToolSwitches {
        browser: false,
        computer: true,
    }
    .save(&path)
    .unwrap();
    let mut want: Vec<&str> = LEAD_TOOLS.into();
    want.push("computer");
    want.sort();
    assert_eq!(names(&c).await, want);
    // Negative control: a file that is not JSON is every switch off.
    std::fs::write(&path, "{not json").unwrap();
    assert_eq!(names(&c).await, LEAD_TOOLS);
    // The host still decides: a switch on where the host has no browser (the daemon) lists nothing extra. That is
    // the app's own rule (`AppHarness::caps`), proved in app/src-tauri/src/live.rs; here the file alone.
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn approve_matches_claude_permission_prompt_shape() {
    let asked = Arc::new(Mutex::new(vec![]));
    let c = client(Arc::new(harness(Decision::Allow, asked.clone())), 0).await;
    let (ok, v) = call(
        &c,
        "approve",
        json!({"tool_name":"Bash","input":{"command":"git fetch"}}),
    )
    .await;
    assert!(ok);
    assert_eq!(
        v,
        json!({"behavior":"allow","updatedInput":{"command":"git fetch"}})
    );
    assert_eq!(asked.lock().unwrap()[0], "run-d0: Bash: git fetch");
    let (_, forged) = call(
        &c,
        "approve",
        json!({"tool_name":"elicitation",
        "input":{"message":"Files: Choose","questions":[{"question":"Project"}]}}),
    )
    .await;
    assert_eq!(forged["behavior"], "deny");
    assert_eq!(asked.lock().unwrap().len(), 1);
    let c = client(Arc::new(harness(Decision::Deny, Arc::default())), 0).await;
    let (_, v) = call(
        &c,
        "approve",
        json!({"tool_name":"Bash","input":{"command":"git push"}}),
    )
    .await;
    assert_eq!(v["behavior"], "deny");
}

#[tokio::test]
async fn delegate_then_await_with_sub_agent_approval() {
    let asked = Arc::new(Mutex::new(vec![]));
    let c = client(Arc::new(harness(Decision::Allow, asked.clone())), 0).await;
    let (ok, v) = call(
        &c,
        "delegate",
        json!({"agent":"codex","prompt":"approve a git fetch"}),
    )
    .await;
    assert!(ok, "{v}");
    let task = v["task_id"].as_str().unwrap().to_string();
    let (_, r) = call(&c, "await", json!({"task_id": task, "timeout_ms": 10000})).await;
    assert_eq!(r["status"], "done", "{r}");
    assert!(
        r["result"].as_str().unwrap().contains("decision=accept"),
        "{r}"
    );
    let approval = asked.lock().unwrap()[0].clone();
    let run_id = approval.split_once(": Bash: git fetch").unwrap().0;
    assert_eq!(
        sequence_core::runs::thread_id_from_run_id(run_id),
        r["thread_id"].as_i64(),
        "sub-agent approval is tagged with its unique run identity: {approval}"
    );
}

/// Wave 6: a lead asked for Claude Haiku 5.5 and the side thread ran Sonnet, because `delegate` took no model or
/// effort. The fake Claude reports the `--model` it was started with as its session's model, so the child's own init line
/// says what really ran; over the socket too (what `seqd mcp` forwards).
#[tokio::test]
async fn a_delegated_thread_runs_the_model_and_effort_the_lead_asked_for() {
    let (tx, mut log) = tokio::sync::mpsc::unbounded_channel();
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let h = LocalHarness::with_log(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        fake_spawner(),
        DEFAULT_MAX_DEPTH,
        tx,
    );
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-model-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    let s = serve(path, hd).await;
    let c = client(Arc::new(s), 0).await;
    let (ok, v) = call(
        &c,
        "delegate",
        json!({"agent": "claude", "prompt": "summarize the diff", "model": "Claude Haiku 5.5", "effort": "low"}),
    )
    .await;
    assert!(ok, "{v}");
    let (_, r) = call(
        &c,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 20000}),
    )
    .await;
    assert_eq!(r["status"], "done", "{r}");
    let (mut asked, mut ran) = (None, None);
    while let Ok(l) = log.try_recv() {
        match l {
            HarnessLog::Delegated { model, effort, .. } => asked = Some((model, effort)),
            HarnessLog::SubAgent {
                event: seq_providers::AgentEvent::Session { model, .. },
                ..
            } => ran = Some(model),
            _ => {}
        }
    }
    assert_eq!(
        asked,
        Some((Some("claude-haiku-5-5".into()), Some("low".into())))
    );
    assert_eq!(
        ran.as_deref(),
        Some("claude-haiku-5-5"),
        "the child CLI was started with --model claude-haiku-5-5"
    );
    // A model the agent cannot run is refused with the reason, and no thread starts.
    let (ok, why) = call(
        &c,
        "delegate",
        json!({"agent": "claude", "prompt": "x", "model": "gpt-6-luna turbo"}),
    )
    .await;
    assert!(
        !ok && why.as_str().unwrap().contains("has no model"),
        "{why}"
    );
    let (ok, why) = call(
        &c,
        "delegate",
        json!({"agent": "claude", "prompt": "x", "model": "haiku", "effort": "warp"}),
    )
    .await;
    assert!(!ok && why.as_str().unwrap().contains("effort"), "{why}");
}

#[tokio::test]
async fn await_times_out_as_running_and_unknown_task_errors() {
    let c = client(Arc::new(harness(Decision::Allow, Arc::default())), 0).await;
    let (_, v) = call(
        &c,
        "delegate",
        json!({"agent":"codex","prompt":"hold this"}),
    )
    .await;
    let (_, r) = call(
        &c,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 50}),
    )
    .await;
    assert_eq!(r["status"], "running");
    let (ok, _) = call(&c, "await", json!({"task_id": "task-999"})).await;
    assert!(!ok);
}

#[tokio::test]
async fn depth_cap_stops_recursive_delegation() {
    let h = harness(Decision::Allow, Arc::default());
    let c1 = client(Arc::new(h.clone()), 1).await;
    let (ok, _) = call(&c1, "delegate", json!({"agent":"acp","prompt":"hi"})).await;
    assert!(ok, "depth 1 may still delegate (cap 2)");
    let c2 = client(Arc::new(h.clone()), 2).await;
    let (ok, v) = call(&c2, "delegate", json!({"agent":"acp","prompt":"hi"})).await;
    assert!(!ok);
    assert!(v.as_str().unwrap().contains("depth cap"), "{v}");
    let direct = h
        .delegate(
            &Caller {
                run_id: "x".into(),
                depth: 5,
            },
            &DelegateArgs::new("acp", "hi"),
        )
        .await;
    assert_eq!(
        direct.unwrap_err(),
        HarnessError::DepthCap(2),
        "the harness enforces the cap too, not just the server"
    );
}

#[tokio::test]
async fn memory_is_shared_within_a_chat_and_not_across_unrelated_runs() {
    // Factory ticket 15: a note a run writes is its chat's, not global. The same run finds it; an unrelated run (another
    // chat, no project) does not. A side thread of the same chat reads it (`memory_scope_tests` in `local.rs`).
    // Changed contract (ticket 1556): "workspace"/"team" name the workspace brain and are refused where a run's project
    // links none; "agent" files the note at the run's own place (its chat here).
    let h = harness(Decision::Allow, Arc::default());
    let lead = client(Arc::new(h.clone()), 0).await;
    let other = client(Arc::new(h.clone()), 1).await;
    let (ok, _) = call(
        &lead,
        "memory_write",
        json!({"scope":"agent","key":"branch","body":"use rebase, never merge"}),
    )
    .await;
    assert!(ok);
    let (_, v) = call(&lead, "memory_read", json!({"query":"rebase"})).await;
    assert_eq!(
        v,
        json!([{"scope":"agent","key":"branch","body":"use rebase, never merge"}])
    );
    let (_, v) = call(&other, "memory_read", json!({"query":"rebase"})).await;
    assert_eq!(v, json!([]), "another chat never reads it");
    let (ok, v) = call(
        &lead,
        "memory_write",
        json!({"scope":"galaxy","key":"k","body":"b"}),
    )
    .await;
    assert!(!ok, "unknown scope rejected");
    // Nov 20: a Devin Pilot wrote scope "project", got "unknown scope project" and had to probe for the right one. The
    // refusal names the scopes and that a project is its own field.
    let text = v.to_string();
    for word in ["personal", "agent", "workspace", "team", "project"] {
        assert!(text.contains(word), "{word}: {text}");
    }
}

#[tokio::test]
async fn socket_transport_round_trip_and_fail_closed() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let h: Arc<dyn Harness> = Arc::new(harness(Decision::Allow, Arc::default()));
    let s = serve(path, h).await;
    let caller = Caller {
        run_id: "lead".into(),
        depth: 0,
    };
    assert_eq!(
        s.approve(&caller, "Bash", &json!({"command":"ls"})).await,
        Decision::Allow
    );
    // Changed contract (ticket 1556): "team" needs a workspace to write into; "agent" files at the run's own place.
    s.memory_write(
        &caller,
        MemoryEntry {
            scope: "agent".into(),
            key: "k".into(),
            body: "v".into(),
            project: None,
            aliases: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(s.memory_read(&caller, "", 5).await.unwrap().len(), 1);
    // Wave 43: the teammate memory op is forwarded (not "unknown op"), and a harness with no teammates refuses it.
    let no = s
        .teammate_memory(
            &caller,
            &TeammateMemoryArgs {
                action: "list".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(no.contains("only an AI teammate"), "{no}");
    let t = s
        .delegate(&caller, &DelegateArgs::new("codex", "hi"))
        .await
        .unwrap();
    assert_eq!(
        s.await_task(&caller, &t, 10_000).await.unwrap().status,
        TaskStatus::Done
    );
    assert_eq!(
        s.delegate(
            &Caller {
                run_id: "deep".into(),
                depth: 2
            },
            &DelegateArgs::new("codex", "hi")
        )
        .await
        .unwrap_err(),
        HarnessError::DepthCap(2)
    );
    let dead = SocketHarness {
        path: dir.join("missing.sock"),
    };
    assert_eq!(
        dead.approve(&caller, "Bash", &json!({})).await,
        Decision::Deny,
        "unreachable harness denies"
    );
}

#[tokio::test]
async fn memory_read_ranks_best_match_first_and_filters_scope() {
    let h = harness(Decision::Allow, Arc::default());
    let c = client(Arc::new(h.clone()), 0).await;
    // Changed contract (ticket 1556): "workspace" needs a workspace to write into; "agent" files at the run's own place.
    for (scope, key, body) in [
        (
            "agent",
            "ship",
            "ship via vercel; verify the ship log, then ship again",
        ),
        ("agent", "build", "cargo build, then ship once"),
        ("personal", "style", "ship small diffs"),
    ] {
        let (ok, _) = call(
            &c,
            "memory_write",
            json!({"scope":scope,"key":key,"body":body}),
        )
        .await;
        assert!(ok);
    }
    let (_, v) = call(&c, "memory_read", json!({"query":"ship"})).await;
    let keys: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys[0], "ship", "best match first");
    assert_eq!(keys.len(), 3);
    let (_, v) = call(
        &c,
        "memory_read",
        json!({"query":"ship","scope":"personal"}),
    )
    .await;
    assert_eq!(
        v,
        json!([{"scope":"personal","key":"style","body":"ship small diffs"}])
    );
}

/// A `memory_read` page is bounded: the limit clamps to 1..=50 and a body over ~2 KB is cut in the
/// middle and marked; a small note comes through byte-identical.
#[tokio::test]
async fn memory_read_clamps_limit_and_bodies() {
    let h = harness(Decision::Allow, Arc::default());
    let c = client(Arc::new(h.clone()), 0).await;
    // Changed contract (ticket 1556): "workspace" needs a workspace to write into; "agent" files at the run's own place.
    for i in 0..55 {
        let (ok, _) = call(
            &c,
            "memory_write",
            json!({"scope":"agent","key":format!("n{i:02}"),"body":format!("note {i}")}),
        )
        .await;
        assert!(ok);
    }
    // A note over the engine's 2,000-character cap is refused at write; the flat path stored it and the read
    // cut it at ~2 KB.
    let (ok, why) = call(
        &c,
        "memory_write",
        json!({"scope":"agent","key":"huge","body":"z".repeat(10_000)}),
    )
    .await;
    assert!(!ok && why.as_str().unwrap().contains("2000"), "{why}");
    // A note near the cap comes back whole.
    let (ok, _) = call(
        &c,
        "memory_write",
        json!({"scope":"agent","key":"big","body":"z".repeat(1_900)}),
    )
    .await;
    assert!(ok);
    let (ok, v) = call(&c, "memory_read", json!({"limit": 500})).await;
    assert!(ok, "{v}");
    let rows = v.as_array().unwrap();
    assert!(rows.len() <= 50, "the limit clamps at 50: {}", rows.len());
    let big = rows
        .iter()
        .find(|m| m["key"] == "big")
        .expect("the newest note is read");
    assert_eq!(
        big["body"].as_str().unwrap().len(),
        1_900,
        "a body under the note cap is unchanged"
    );
    assert!(
        rows.iter().any(|m| m["body"] == "note 54"),
        "a small body is unchanged"
    );
    let (_, one) = call(&c, "memory_read", json!({"limit": 0})).await;
    assert_eq!(one.as_array().unwrap().len(), 1, "the floor is 1");
}

fn logged(
    decision: Decision,
) -> (
    Arc<LocalHarness>,
    tokio::sync::mpsc::UnboundedReceiver<HarnessLog>,
    i64,
) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let approver: Approver = Arc::new(move |_a: ApprovalAsk| async move { decision }.boxed());
    let spawner: Spawner = Arc::new(|_a: Spawn| {
        async move { Err::<Box<dyn seq_providers::Session>, String>("no sessions here".into()) }
            .boxed()
    });
    let store = sequence_core::Store::memory_db().unwrap();
    let thread = store.create_thread("Harness", "codex", None).unwrap();
    let h = LocalHarness::with_log(store, approver, spawner, DEFAULT_MAX_DEPTH, tx);
    (h, rx, thread)
}

#[tokio::test]
async fn artifact_publishes_versions_by_id_and_title() {
    let (h, mut log, thread) = logged(Decision::Allow);
    h.bind_run("run-d0", thread);
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, v1) = call(
        &c,
        "artifact",
        json!({"title": "Sequence landing page", "kind": "html", "content": "<h1>Sequence</h1>"}),
    )
    .await;
    assert!(ok, "{v1}");
    assert_eq!(
        v1,
        json!({"id": "sequence-landing-page", "version": 1, "title": "Sequence landing page", "kind": "html"})
    );
    // The id it returned updates it; the same content again is the same version, not a new one.
    let (_, v2) = call(
        &c,
        "artifact",
        json!({"id": "sequence-landing-page", "kind": "html", "content": "<h1>Sequence Next</h1>"}),
    )
    .await;
    assert_eq!(
        (&v2["id"], &v2["version"]),
        (&json!("sequence-landing-page"), &json!(2))
    );
    let (_, same) = call(
        &c,
        "artifact",
        json!({"id": "sequence-landing-page", "kind": "html", "content": "<h1>Sequence Next</h1>"}),
    )
    .await;
    assert_eq!(same["version"], 2);
    // A different title is a different artifact; markdown is a kind of its own.
    let (_, notes) = call(
        &c,
        "artifact",
        json!({"title": "Notes", "kind": "markdown", "content": "# Notes"}),
    )
    .await;
    assert_eq!(
        (&notes["id"], &notes["version"], &notes["kind"]),
        (&json!("notes"), &json!(1), &json!("markdown"))
    );
    // Refusals carry the reason and store nothing.
    let (ok, why) = call(
        &c,
        "artifact",
        json!({"title": "x", "kind": "pdf", "content": "x"}),
    )
    .await;
    assert!(!ok);
    assert!(
        why.as_str()
            .unwrap()
            .contains("html, markdown, svg, csv, json"),
        "{why}"
    );
    let mut stored = vec![];
    while let Ok(l) = log.try_recv() {
        if let HarnessLog::Artifact {
            id,
            version,
            run_id,
            ..
        } = l
        {
            stored.push((run_id, id, version));
        }
    }
    let row = |id: &str, v: i64| ("run-d0".to_string(), id.to_string(), v);
    assert_eq!(
        stored,
        [
            row("sequence-landing-page", 1),
            row("sequence-landing-page", 2),
            row("sequence-landing-page", 2),
            row("notes", 1)
        ]
    );
}

/// Slice 7c: a card's link to a ticket, a Page or a file opens beside the run's thread, so `show` takes it only from a
/// run bound to one; the same card from an unbound run is refused.
#[tokio::test]
async fn show_takes_a_link_beside_the_thread_only_from_a_run_in_one() {
    let card = json!({"items": [
        {"label": "Ticket", "href": "sequence://ticket/7"},
        {"label": "Report", "href": "sequence://page/weekly-report"},
        {"label": "Form", "href": "sequence://file/src/form.tsx"}
    ]});
    let (h, _log, thread) = logged(Decision::Allow);
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, why) = call(&c, "show", json!({"kind": "links", "data": card})).await;
    assert!(!ok, "no thread, no place beside it: {why}");
    h.bind_run("run-d0", thread);
    let (ok, v) = call(&c, "show", json!({"kind": "links", "data": card})).await;
    assert!(ok, "{v}");
}

#[tokio::test]
async fn inline_references_require_the_app_even_with_a_bound_harness_thread() {
    let (h, mut log, thread) = logged(Decision::Allow);
    h.bind_run("run-d0", thread);
    let c = client(Arc::new(h), 0).await;
    for args in [
        json!({"kind":"file","data":{"path":"report.csv"}}),
        json!({"kind":"artifact","data":{"id":"forecast"}}),
    ] {
        let (ok, why) = call(&c, "show", args).await;
        assert!(!ok, "{why}");
        assert!(why.as_str().unwrap().contains("app"), "{why}");
    }
    assert!(log.try_recv().is_err());
}

#[tokio::test]
async fn show_checks_the_card_shape_and_names_the_kinds() {
    let (h, mut log, _) = logged(Decision::Allow);
    let c = client(Arc::new(h), 0).await;
    let chart = json!({"title": "Tokens", "labels": ["Mon", "Tue"], "series": [{"name": "Claude", "color": "#D97757", "values": [3, 4]}], "source": "log"});
    let (ok, v) = call(&c, "show", json!({"kind": "chart", "data": chart})).await;
    assert!(ok, "{v}");
    assert_eq!(v, json!({"ok": true, "kind": "chart"}));
    assert!(
        matches!(log.try_recv(), Ok(HarnessLog::Widget { widget, data, .. }) if widget == "chart" && data == chart)
    );
    let (ok, why) = call(&c, "show", json!({"kind": "pie", "data": {}})).await;
    assert!(!ok);
    assert!(
        why.as_str()
            .unwrap()
            .contains("stats, table, explorer, chart, checklist, links, sources"),
        "{why}"
    );
    let (ok, why) = call(
        &c,
        "show",
        json!({"kind": "table", "data": {"cols": ["a"]}}),
    )
    .await;
    assert!(!ok, "{why}");
    assert!(log.try_recv().is_err(), "a refused card reaches nobody");
}

/// A harness that does not implement the tools (none of the old ones did) refuses: no silent success.
#[tokio::test]
async fn a_harness_without_a_chat_refuses_artifacts_and_cards() {
    struct Bare;
    #[async_trait::async_trait]
    impl Harness for Bare {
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
    let c = client(Arc::new(Bare), 0).await;
    let (ok, why) = call(
        &c,
        "artifact",
        json!({"title": "x", "kind": "html", "content": "<p>x</p>"}),
    )
    .await;
    assert!(!ok && why.as_str().unwrap().contains("no chat"), "{why}");
    let (ok, _) = call(&c, "show", json!({"kind": "links", "data": {"items": []}})).await;
    assert!(!ok);
}

#[tokio::test]
async fn artifact_and_show_cross_the_socket() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-art-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let (h, mut log, thread) = logged(Decision::Allow);
    h.bind_run("t7-codex-1", thread);
    let hd: Arc<dyn Harness> = Arc::new(h);
    let s = serve(path.clone(), hd).await;
    let caller = Caller {
        run_id: "t7-codex-1".into(),
        depth: 0,
    };
    let r = s
        .artifact(
            &caller,
            ArtifactArgs {
                id: None,
                title: Some("Report".into()),
                kind: "csv".into(),
                content: "a,b\n1,2\n".into(),
                open: false,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (r.id.as_str(), r.version, r.kind.as_str()),
        ("report", 1, "csv")
    );
    s.show(
        &caller,
        "links",
        &json!({"items": [{"label": "Docs", "href": "https://example.com"}]}),
    )
    .await
    .unwrap();
    let err = s
        .show(
            &caller,
            "links",
            &json!({"items": [{"label": "x", "href": "file:///etc"}]}),
        )
        .await;
    assert!(err.is_err());
    let kinds: Vec<String> = std::iter::from_fn(|| log.try_recv().ok())
        .map(|l| match l {
            HarnessLog::Artifact { run_id, .. } => format!("artifact {run_id}"),
            HarnessLog::Widget { run_id, widget, .. } => format!("widget {widget} {run_id}"),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(kinds, ["artifact t7-codex-1", "widget links t7-codex-1"]);
    // Fail closed: an unreachable harness publishes nothing and says so.
    let dead = SocketHarness {
        path: dir.join("missing.sock"),
    };
    let none = ArtifactArgs {
        id: None,
        title: Some("x".into()),
        kind: "html".into(),
        content: "x".into(),
        open: false,
    };
    assert!(dead.artifact(&caller, none).await.is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// Wave 7, delegation: ten sub-agents are ten visible sub-threads, and the lead can reach them again.

/// A harness whose spawner records every `Spawn` it is asked for, on the fake CLIs, with a team of `limit`.
fn team_harness(limit: usize) -> (Arc<LocalHarness>, Arc<Mutex<Vec<Spawn>>>) {
    let seen: Arc<Mutex<Vec<Spawn>>> = Arc::default();
    let inner = fake_spawner();
    let s2 = seen.clone();
    let spawner: Spawner = Arc::new(move |sp: Spawn| {
        s2.lock().unwrap().push(sp.clone());
        inner(sp)
    });
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let h = LocalHarness::with_team_limit(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        spawner,
        DEFAULT_MAX_DEPTH,
        tx,
        limit,
    );
    (h, seen)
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

/// Changed contract (T-178): extras are refused, not queued as hidden or visible threads.
/// A Codex lead that asks for ten GPT-6 Luna sub-agents gets the cap on the list (on the model
/// asked for), and a further `delegate` names the budget. A lead that started none lists none.
#[tokio::test]
async fn a_fourth_concurrent_child_is_refused() {
    let (h, seen) = team_harness(3);
    let lead = client(Arc::new(h.clone()), 0).await;
    for i in 0..3 {
        let (ok, v) = call(
            &lead,
            "delegate",
            json!({"agent": "codex", "prompt": format!("hold check number {i}"), "model": "GPT-6 Luna"}),
        )
        .await;
        assert!(ok, "{v}");
    }
    let (ok, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "hold check number 3", "model": "GPT-6 Luna"}),
    )
    .await;
    assert!(!ok, "{v}");
    let text = if v.is_string() {
        v.as_str().unwrap().to_string()
    } else {
        v.to_string()
    };
    assert!(text.contains("child-agent budget reached (3)"), "{v}");
    let (ok, list) = call(&lead, "threads", json!({})).await;
    assert!(ok, "{list}");
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 3, "the refused call made no thread: {list:?}");
    assert!(list
        .iter()
        .all(|t| t["agent"] == "codex" && t["model"] == "GPT-6 Luna"));
    assert!(list.iter().all(|t| t["status"] == "running"), "{list:?}");
    assert_eq!(seen.lock().unwrap().len(), 3);
    // A different lead sees none of them.
    let other = LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed()),
        fake_spawner(),
        DEFAULT_MAX_DEPTH,
    );
    let stranger = client(Arc::new(other), 0).await;
    let (_, none) = call(&stranger, "threads", json!({})).await;
    assert_eq!(none, json!([]));
}

/// Parallel `delegate` calls cannot all pass the cap: the check and the new thread are one step.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_delegates_never_exceed_the_cap() {
    for round in 0..40 {
        let (h, _seen) = team_harness(3);
        let gate = Arc::new(tokio::sync::Barrier::new(4));
        let mut jobs = vec![];
        for i in 0..4 {
            let (h, gate) = (h.clone(), gate.clone());
            jobs.push(tokio::spawn(async move {
                let caller = Caller {
                    run_id: "run-d0".into(),
                    depth: 0,
                };
                let args = DelegateArgs::new("codex", &format!("hold check number {i}"));
                gate.wait().await;
                h.delegate(&caller, &args).await
            }));
        }
        let mut ok = 0;
        for j in jobs {
            match j.await.unwrap() {
                Ok(_) => ok += 1,
                Err(e) => assert!(
                    e.to_string().contains("child-agent budget reached (3)"),
                    "{e}"
                ),
            }
        }
        assert_eq!(ok, 3, "round {round}");
    }
}

/// A setup's `seq-max-agents` below the chat cap refuses first, and a resume takes a token like a new child.
#[tokio::test]
async fn a_profile_cap_below_the_chat_cap_refuses_and_a_resume_takes_a_token() {
    let (h, _seen) = team_harness(3);
    let lead = client(Arc::new(h.clone()), 0).await;
    h.set_profile_cap("run-d0", 2);
    let (ok, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "quick check"}),
    )
    .await;
    assert!(ok, "{v}");
    let (_, r) = call(
        &lead,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 30000}),
    )
    .await;
    let done = r["thread_id"].as_i64().unwrap();
    for i in 0..2 {
        let (ok, v) = call(
            &lead,
            "delegate",
            json!({"agent": "codex", "prompt": format!("hold check number {i}")}),
        )
        .await;
        assert!(ok, "{v}");
    }
    let (ok, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "hold three"}),
    )
    .await;
    assert!(!ok, "{v}");
    let (ok, v) = call(
        &lead,
        "thread_message",
        json!({"thread_id": done, "prompt": "again"}),
    )
    .await;
    assert!(!ok, "{v}");
    let text = v.to_string();
    assert!(
        text.contains("capacity_exhausted")
            && text.contains("do not retry")
            && text.contains("(2)"),
        "{v}"
    );
}

/// A read-only child with no model named starts on Haiku 5.5; a lead-named model wins; a writer keeps the CLI default.
#[tokio::test]
async fn a_read_only_child_starts_on_haiku_unless_the_lead_names_a_model() {
    let (h, seen) = team_harness(3);
    let lead = client(Arc::new(h.clone()), 0).await;
    for args in [
        json!({"agent": "claude", "prompt": "look at the logs", "readonly": true}),
        json!({"agent": "claude", "prompt": "look at the logs again", "readonly": true, "model": "opus"}),
        json!({"agent": "claude", "prompt": "write the fix"}),
    ] {
        let (ok, v) = call(&lead, "delegate", args).await;
        assert!(ok, "{v}");
    }
    let seen = seen.lock().unwrap();
    let on_haiku = |s: &Spawn| s.args.iter().any(|a| a == "claude-haiku-5-5");
    assert_eq!(
        seen.iter().map(on_haiku).collect::<Vec<_>>(),
        [true, false, false],
        "{:?}",
        seen.iter().map(|s| &s.args).collect::<Vec<_>>()
    );
}

/// Changed contract (T-178): three finish, then another can start. Each result names its
/// agent and model. Concurrent refusal is `a_fourth_concurrent_child_is_refused`.
#[tokio::test]
async fn children_finish_and_free_the_child_budget() {
    let (h, _seen) = team_harness(3);
    let lead = client(Arc::new(h.clone()), 0).await;
    let mut tasks = vec![];
    for i in 0..3 {
        let (ok, v) = call(
            &lead,
            "delegate",
            json!({"agent": "codex", "prompt": format!("check number {i}"), "model": "gpt-6-luna"}),
        )
        .await;
        assert!(ok, "{v}");
        tasks.push(v["task_id"].as_str().unwrap().to_string());
    }
    for t in &tasks {
        let (_, r) = call(&lead, "await", json!({"task_id": t, "timeout_ms": 30000})).await;
        assert_eq!(r["status"], "done", "{r}");
        assert_eq!(r["agent"], "codex", "{r}");
        assert_eq!(r["model"], "GPT-6 Luna", "{r}");
        assert!(r["thread_id"].as_i64().is_some(), "{r}");
    }
    let (ok, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "check after a free slot", "model": "gpt-6-luna"}),
    )
    .await;
    assert!(ok, "a finished child frees the budget: {v}");
    let (_, r) = call(
        &lead,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 30000}),
    )
    .await;
    assert_eq!(r["status"], "done", "{r}");
    let (_, list) = call(&lead, "threads", json!({})).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 4);
    assert!(list.iter().all(|t| t["status"] == "done"), "{list:?}");
}

/// Wave 7: asked whether it could talk to an old sub-thread, the lead said it could not reopen or message it.
/// It can list it, read what was said, message it (the thread keeps its conversation and its model), and read the new
/// turn. Threads that are not its own are refused, and a thread that is still working is not talked over.
#[tokio::test]
async fn a_lead_lists_reads_and_messages_an_earlier_subthread() {
    let (h, seen) = team_harness(4);
    let lead = client(Arc::new(h.clone()), 0).await;
    let (_, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "Check the header", "model": "GPT-6 Luna", "effort": "low"}),
    )
    .await;
    let (_, r1) = call(
        &lead,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 20000}),
    )
    .await;
    let tid = r1["thread_id"].as_i64().unwrap();
    let (ok, read) = call(&lead, "thread_read", json!({"thread_id": tid})).await;
    assert!(ok, "{read}");
    assert_eq!(read["status"], "done");
    let msgs = read["messages"].as_array().unwrap();
    assert_eq!(msgs[0]["role"], "lead");
    assert_eq!(msgs[0]["text"], "Check the header");
    assert_eq!(msgs[1]["role"], "agent");
    // Message it: a new turn of the same thread.
    let (ok, m) = call(
        &lead,
        "thread_message",
        json!({"thread_id": tid, "prompt": "Now check the footer"}),
    )
    .await;
    assert!(ok, "{m}");
    let (_, r2) = call(
        &lead,
        "await",
        json!({"task_id": m["task_id"], "timeout_ms": 20000}),
    )
    .await;
    assert_eq!(r2["status"], "done", "{r2}");
    assert_eq!(
        r2["thread_id"].as_i64(),
        Some(tid),
        "the same thread answered"
    );
    assert_eq!(r2["model"], "GPT-6 Luna");
    assert!(
        r2["result"].as_str().unwrap().contains("Check the header"),
        "it kept its conversation: {r2}"
    );
    let (_, after) = call(&lead, "thread_read", json!({"thread_id": tid})).await;
    let texts: Vec<&str> = after["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts.len(), 4, "two turns, two replies: {texts:?}");
    assert_eq!(texts[2], "Now check the footer");
    // Same model and effort as the first turn.
    let spawns = seen.lock().unwrap().clone();
    assert_eq!(spawns.len(), 2);
    assert_eq!(spawns[0].args, spawns[1].args, "{spawns:?}");
    assert!(spawns[1].args.iter().any(|a| a == "model=gpt-6-luna"));
    // Still one thread on the list.
    let (_, list) = call(&lead, "threads", json!({})).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    // Negative controls: a thread that does not exist, and one that is still working.
    let (ok, why) = call(&lead, "thread_read", json!({"thread_id": 99999})).await;
    assert!(!ok && why.as_str().unwrap().contains("no thread"), "{why}");
    let (_, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "hold on"}),
    )
    .await;
    let (_, busy) = call(
        &lead,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 50}),
    )
    .await;
    assert_eq!(busy["status"], "running");
    let (ok, why) = call(
        &lead,
        "thread_message",
        json!({"thread_id": busy["thread_id"], "prompt": "hurry"}),
    )
    .await;
    assert!(
        !ok && why.as_str().unwrap().contains("still working"),
        "{why}"
    );
}

/// The list, read and message tools work over the socket `seqd mcp` uses, and another lead's threads are refused there.
#[tokio::test]
async fn subthread_tools_cross_the_socket_and_stay_with_their_lead() {
    let (h, _) = team_harness(4);
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-team-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    let s = serve(path, hd).await;
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let t = s
        .delegate(&lead, &DelegateArgs::new("codex", "Check A"))
        .await
        .unwrap();
    let r = s.await_task(&lead, &t, 20_000).await.unwrap();
    let tid = r.thread_id.unwrap();
    assert_eq!(s.threads(&lead).await.unwrap().len(), 1);
    assert_eq!(
        s.thread_read(&lead, tid, 10).await.unwrap().messages.len(),
        2
    );
    let m = s.thread_message(&lead, tid, "and B").await.unwrap();
    assert_eq!(
        s.await_task(&lead, &m, 20_000).await.unwrap().status,
        TaskStatus::Done
    );
    // Another lead on the same harness cannot read or message it.
    let other = Caller {
        run_id: "lead-b".into(),
        depth: 0,
    };
    s.delegate(&other, &DelegateArgs::new("codex", "Mine"))
        .await
        .unwrap();
    let err = s
        .thread_read(&other, tid, 10)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("not one of your"), "{err}");
    assert!(s.thread_message(&other, tid, "x").await.is_err());
}

/// Wave 61: `thread_archive` archives a finished side thread (tool and socket), refuses another lead's thread, and a
/// `thread_message` brings it back.
#[tokio::test]
async fn thread_archive_archives_a_finished_thread_and_a_message_restores_it() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let (_, v) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "Check A"}),
    )
    .await;
    let (_, r) = call(
        &c,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 20000}),
    )
    .await;
    let tid = r["thread_id"].as_i64().unwrap();
    let (ok, t) = call(&c, "thread_archive", json!({"thread_id": tid})).await;
    assert!(ok, "{t}");
    assert_eq!(t["archived"], true);
    let (_, list) = call(&c, "threads", json!({})).await;
    assert_eq!(list[0]["archived"], true);
    let (_, t) = call(
        &c,
        "thread_archive",
        json!({"thread_id": tid, "archived": false}),
    )
    .await;
    assert!(t.get("archived").is_none(), "{t}");
    call(&c, "thread_archive", json!({"thread_id": tid})).await;
    // A message to it un-archives.
    let (_, m) = call(
        &c,
        "thread_message",
        json!({"thread_id": tid, "prompt": "more"}),
    )
    .await;
    let (_, list) = call(&c, "threads", json!({})).await;
    assert!(list[0].get("archived").is_none(), "{list}");
    call(
        &c,
        "await",
        json!({"task_id": m["task_id"], "timeout_ms": 20000}),
    )
    .await;
    // Not another lead's thread.
    let other = Caller {
        run_id: "lead-b".into(),
        depth: 0,
    };
    h.delegate(&other, &DelegateArgs::new("codex", "Mine"))
        .await
        .unwrap();
    assert!(h.thread_archive(&other, tid, true).await.is_err());
}

/// The same over the socket `seqd mcp` uses.
#[tokio::test]
async fn thread_archive_crosses_the_socket() {
    let (h, _) = team_harness(4);
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-arch-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    let s = serve(path, hd).await;
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let t = s
        .delegate(&lead, &DelegateArgs::new("codex", "Check A"))
        .await
        .unwrap();
    let tid = s
        .await_task(&lead, &t, 20_000)
        .await
        .unwrap()
        .thread_id
        .unwrap();
    assert!(s.thread_archive(&lead, tid, true).await.unwrap().archived);
    assert!(s.threads(&lead).await.unwrap()[0].archived);
    assert!(!s.thread_archive(&lead, tid, false).await.unwrap().archived);
}

/// Dogfooding: asked "is this the right title for this thread?", an agent had no way to rename it. `thread rename` and
/// `thread settle` with no thread act on the caller's own thread, by the tool and over the socket `seqd mcp` uses; a
/// thread of another chat the person never mentioned is refused, and the refusal names the mention that hands it over.
#[tokio::test]
async fn thread_rename_and_settle_reach_the_callers_own_thread_by_tool_and_socket() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, t) = call(
        &c,
        "thread",
        json!({"action": "rename", "title": "Drone RL benchmark plan"}),
    )
    .await;
    assert!(ok, "{t}");
    assert_eq!(t["title"], "Drone RL benchmark plan");
    let own = t["thread_id"].as_i64().unwrap();
    let (ok, t) = call(&c, "thread", json!({"action": "settle"})).await;
    assert!(ok, "{t}");
    assert_eq!(
        (t["thread_id"].as_i64(), t["settled"].as_bool()),
        (Some(own), Some(true))
    );
    let (ok, why) = call(&c, "thread", json!({"action": "rename"})).await;
    assert!(!ok && why.as_str().unwrap().contains("title"), "{why}");

    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-edit-")
        .tempdir()
        .unwrap();
    let s = serve(_dir.path().join("h.sock"), Arc::new(h.clone())).await;
    let other = Caller {
        run_id: "lead-b".into(),
        depth: 0,
    };
    let settle = ThreadEdit::Settle;
    assert!(s.thread_edit(&other, None, &settle).await.unwrap().settled);
    let why = s
        .thread_edit(&other, Some(own), &settle)
        .await
        .unwrap_err()
        .to_string();
    assert!(why.contains(&format!("@thread:{own}")), "{why}");
}

/// The harness server lists the team tools beside the others, and its instructions send a lead to `delegate`. Changed
/// contract (polish 1.2): what the earlier sub-threads are for is in the thread tool's description, and crediting the
/// agent and model that made a result is in `await`'s, where the lead reads it with the result, instead of in the note
/// every request carries.
#[tokio::test]
async fn the_server_names_the_team_tools_and_steers_leads_to_delegate() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h), 0).await;
    // Polish 1.5: one `thread` tool with an action lists, reads, messages and archives them.
    let n = names(&c).await;
    assert!(n.iter().any(|x| x == "thread"), "{n:?}");
    for gone in ["threads", "thread_read", "thread_message", "thread_archive"] {
        assert!(!n.iter().any(|x| x == gone), "{n:?}");
    }
    let ins = c
        .peer_info()
        .and_then(|i| i.instructions.clone())
        .unwrap_or_default();
    assert!(ins.contains("seq delegate tool"), "{ins}");
    // Changed contract (polish 1.7): the CLIs' own sub-agent tools are switched off in code where the harness is
    // attached (Claude `--disallowedTools`, Codex `multi_agent` false), so the note no longer asks the model not to use them.
    assert!(!ins.contains("built-in"), "{ins}");
    let tools = c.list_all_tools().await.unwrap();
    let awaited = tools
        .iter()
        .find(|t| t.name == "await")
        .and_then(|t| t.description.clone())
        .unwrap_or_default();
    assert!(
        awaited.contains("agent and model") && awaited.contains("credit"),
        "{awaited}"
    );
}

/// A session that answers once its gate opens: the test publishes the child's page while the child is still working.
struct Gated {
    rx: tokio::sync::mpsc::Receiver<seq_providers::AgentEvent>,
    tx: tokio::sync::mpsc::Sender<seq_providers::AgentEvent>,
    gate: Arc<tokio::sync::Notify>,
    reply: String,
}
#[async_trait::async_trait]
impl seq_providers::Session for Gated {
    fn id(&self) -> Option<String> {
        None
    }
    fn events(&mut self) -> &mut tokio::sync::mpsc::Receiver<seq_providers::AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, _text: &str) -> seq_providers::Result<()> {
        let (tx, gate, reply) = (self.tx.clone(), self.gate.clone(), self.reply.clone());
        tokio::spawn(async move {
            gate.notified().await;
            let _ = tx
                .send(seq_providers::AgentEvent::Text {
                    delta: reply,
                    phase: None,
                })
                .await;
            let _ = tx
                .send(seq_providers::AgentEvent::Done {
                    summary: String::new(),
                })
                .await;
        });
        Ok(())
    }
    async fn steer(&mut self, _: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn respond(&mut self, _: &str, _: Decision) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Ok(String::new())
    }
    async fn close(&mut self) {}
}

/// Wave 7: the page was built by a Claude task and the Codex lead said "page not by Codex". What a side thread
/// publishes is copied into the lead's thread, and `await` says which agent and model made it and which pages, so the
/// lead credits the right one.
#[tokio::test]
async fn a_childs_page_comes_back_to_the_lead_with_its_agent_and_model() {
    let gate = Arc::new(tokio::sync::Notify::new());
    let g2 = gate.clone();
    let child_run = Arc::new(Mutex::new(None::<String>));
    let run_capture = child_run.clone();
    let spawner: Spawner = Arc::new(move |sp: Spawn| {
        *run_capture.lock().unwrap() = Some(sp.run_id.clone());
        let g = g2.clone();
        async move {
            let (tx, rx) = tokio::sync::mpsc::channel(8);
            Ok(Box::new(Gated {
                rx,
                tx,
                gate: g,
                reply: "Built the landing page.".into(),
            }) as Box<dyn seq_providers::Session>)
        }
        .boxed()
    });
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let h = LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        spawner,
        DEFAULT_MAX_DEPTH,
    );
    let lead = Caller {
        run_id: "codex-lead".into(),
        depth: 0,
    };
    let task = h
        .delegate(
            &lead,
            &DelegateArgs {
                model: Some("Haiku 5.5".into()),
                ..DelegateArgs::new("claude", "Build the landing page")
            },
        )
        .await
        .unwrap();
    let running = h.await_task(&lead, &task, 20).await.unwrap();
    assert_eq!(running.status, TaskStatus::Running);
    let tid = running.thread_id.unwrap();
    // The child publishes under the actual per-turn identity passed to its provider.
    let child_run_id = child_run.lock().unwrap().clone().unwrap();
    h.bind_run(&child_run_id, tid);
    h.artifact(
        &Caller {
            run_id: child_run_id,
            depth: 1,
        },
        ArtifactArgs {
            id: None,
            title: Some("Landing".into()),
            kind: "html".into(),
            content: "<h1>Landing</h1>".into(),
            open: false,
        },
    )
    .await
    .unwrap();
    gate.notify_one();
    let done = h.await_task(&lead, &task, 10_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done);
    assert_eq!(done.agent.as_deref(), Some("claude"), "not Codex: {done:?}");
    assert_eq!(done.model.as_deref(), Some("Haiku 5.5"));
    assert_eq!(done.artifacts, ["Landing"]);
    assert_eq!(done.result, "Built the landing page.");
    // The lead's own thread lists the page too (its Library), not only the child's.
    assert_eq!(h.artifact_titles("codex-lead"), ["Landing"]);
    let lead_thread = h.threads(&lead).await.unwrap();
    assert_eq!(lead_thread[0].agent, "claude");
    assert_eq!(lead_thread[0].model.as_deref(), Some("Haiku 5.5"));
    let seen = h
        .thread_read(&lead, tid, 10)
        .await
        .unwrap()
        .messages
        .last()
        .unwrap()
        .text
        .clone();
    let persisted: serde_json::Value = serde_json::from_str(&seen).unwrap();
    assert_eq!(persisted["delta"], "Built the landing page.");
}

/// A harness with a screen: it answers `computer` with the args it got and, for a screenshot, a picture.
struct Screen(Arc<Mutex<Vec<Value>>>);
#[async_trait::async_trait]
impl Harness for Screen {
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Deny
    }
    async fn delegate(&self, _: &Caller, _: &DelegateArgs) -> Result<String, HarnessError> {
        Err(HarnessError::Failed("no".into()))
    }
    async fn await_task(&self, _: &Caller, _: &str, _: u64) -> Result<TaskResult, HarnessError> {
        Err(HarnessError::Failed("no".into()))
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
    async fn computer(&self, caller: &Caller, args: &Value) -> Result<ComputerOut, HarnessError> {
        self.0
            .lock()
            .unwrap()
            .push(json!({"run": caller.run_id, "args": args}));
        match args["action"].as_str() {
            Some("screenshot") => Ok(ComputerOut {
                result: json!({"width": 1280, "height": 720, "scale": 0.667, "frame": 1}),
                image: Some("iVBORw0KGgo=".into()),
            }),
            Some("click") => Ok(ComputerOut {
                result: json!({"ok": true}),
                image: None,
            }),
            _ => Err(HarnessError::Failed(
                "The person took over the screen".into(),
            )),
        }
    }
}

/// Wave 27: the `computer` tool crosses the socket `seqd mcp` uses with its args intact (the coordinate, the target) and
/// comes back as MCP content: the header as text, the screenshot as an image block; a refusal is a tool error. A harness
/// without a screen (the local one) refuses: fail closed.
#[tokio::test]
async fn the_computer_tool_crosses_the_socket_and_returns_the_picture() {
    let seen = Arc::new(Mutex::new(vec![]));
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-cu-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let hd: Arc<dyn Harness> = Arc::new(Screen(seen.clone()));
    let s = serve(path, hd).await;
    let c = client(Arc::new(s), 0).await;
    let r = c
        .call_tool(
            CallToolRequestParams::new("computer").with_arguments(
                json!({"action": "screenshot", "target": {"app": "Notepad"}})
                    .as_object()
                    .unwrap()
                    .clone(),
            ),
        )
        .await
        .unwrap();
    assert_ne!(r.is_error, Some(true));
    assert_eq!(r.content.len(), 2, "{r:?}");
    let head: Value = serde_json::from_str(&r.content[0].as_text().unwrap().text).unwrap();
    assert_eq!(
        (head["width"].clone(), head["frame"].clone()),
        (json!(1280), json!(1))
    );
    let img = r.content[1].as_image().expect("an image block");
    assert_eq!(
        (img.data.as_str(), img.mime_type.as_str()),
        ("iVBORw0KGgo=", "image/png")
    );
    // An action: text only, and the args arrive as sent.
    let (ok, v) = call(
        &c,
        "computer",
        json!({"action": "click", "coordinate": [412, 230]}),
    )
    .await;
    assert!(ok && v["ok"] == json!(true), "{v}");
    let got = seen.lock().unwrap().clone();
    assert_eq!(got[0]["run"], "run-d0");
    assert_eq!(got[0]["args"]["target"], json!({"app": "Notepad"}));
    assert_eq!(
        got[1]["args"],
        json!({"action": "click", "coordinate": [412, 230]})
    );
    let (ok, why) = call(&c, "computer", json!({"action": "type", "text": "x"})).await;
    assert!(!ok && why.as_str().unwrap().contains("took over"), "{why}");
    // The local harness has no screen.
    let local = client(Arc::new(harness(Decision::Allow, Arc::default())), 0).await;
    let (ok, why) = call(&local, "computer", json!({"action": "screenshot"})).await;
    assert!(!ok && why.as_str().unwrap().contains("no screen"), "{why}");
}

/// Security review of ux-w17, L5: the local harness's `thread_message` keeps the depth cap `delegate` keeps (a caller
/// at the cap cannot start a turn through an earlier thread either). Changed contract (polish 0.8): `delegate` takes no
/// account, so neither turn names one; the embedder runs both on the caller's thread's account (the app: its lead's pin).
#[tokio::test]
async fn thread_message_keeps_the_depth_cap_and_names_no_account() {
    let (h, seen) = team_harness(4);
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let args = DelegateArgs::new("codex", "Check A");
    let t = h.delegate(&lead, &args).await.unwrap();
    let tid = h
        .await_task(&lead, &t, 20_000)
        .await
        .unwrap()
        .thread_id
        .unwrap();
    let m = h.thread_message(&lead, tid, "and B").await.unwrap();
    h.await_task(&lead, &m, 20_000).await.unwrap();
    let spawns = seen.lock().unwrap().clone();
    assert_eq!(spawns.len(), 2);
    assert!(
        spawns.iter().all(|s| s.account_id.is_none()),
        "no turn of a side thread names an account: {spawns:?}"
    );
    // The same lead, as a caller at the depth cap.
    let deep = Caller {
        run_id: "lead-a".into(),
        depth: DEFAULT_MAX_DEPTH,
    };
    let err = h.thread_message(&deep, tid, "deeper").await.unwrap_err();
    assert!(matches!(err, HarnessError::DepthCap(_)), "{err}");
    // The negative control: below the cap it runs.
    assert!(h.thread_message(&lead, tid, "and C").await.is_ok());
}

// ---- wave 28: the durable handoff inbox ----

/// A session that records the prompts it gets and answers at once; it refuses the prompt while `fail` is set.
struct Spy {
    rx: tokio::sync::mpsc::Receiver<seq_providers::AgentEvent>,
    tx: tokio::sync::mpsc::Sender<seq_providers::AgentEvent>,
    seen: Arc<Mutex<Vec<String>>>,
    fail: Arc<std::sync::atomic::AtomicBool>,
}
#[async_trait::async_trait]
impl seq_providers::Session for Spy {
    fn id(&self) -> Option<String> {
        None
    }
    fn events(&mut self) -> &mut tokio::sync::mpsc::Receiver<seq_providers::AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, text: &str) -> seq_providers::Result<()> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(seq_providers::Error::Closed);
        }
        self.seen.lock().unwrap().push(text.to_string());
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let _ = tx
                .send(seq_providers::AgentEvent::Text {
                    delta: "ok".into(),
                    phase: None,
                })
                .await;
            let _ = tx
                .send(seq_providers::AgentEvent::Done {
                    summary: String::new(),
                })
                .await;
        });
        Ok(())
    }
    async fn steer(&mut self, _: &str) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn interrupt(&mut self) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn respond(&mut self, _: &str, _: Decision) -> seq_providers::Result<()> {
        Ok(())
    }
    async fn fork(&mut self) -> seq_providers::Result<String> {
        Ok(String::new())
    }
    async fn close(&mut self) {}
}

type SpyHarness = (
    Arc<LocalHarness>,
    Arc<Mutex<Vec<String>>>,
    Arc<std::sync::atomic::AtomicBool>,
    Arc<Mutex<Vec<String>>>,
);

fn spy_harness() -> SpyHarness {
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let run_ids: Arc<Mutex<Vec<String>>> = Arc::default();
    let (s2, f2, r2) = (seen.clone(), fail.clone(), run_ids.clone());
    let spawner: Spawner = Arc::new(move |sp: Spawn| {
        r2.lock().unwrap().push(sp.run_id.clone());
        let (seen, fail) = (s2.clone(), f2.clone());
        async move {
            let (tx, rx) = tokio::sync::mpsc::channel(8);
            Ok(Box::new(Spy { rx, tx, seen, fail }) as Box<dyn seq_providers::Session>)
        }
        .boxed()
    });
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let h = LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        spawner,
        DEFAULT_MAX_DEPTH,
    );
    (h, seen, fail, run_ids)
}

async fn child_of(
    h: &Arc<LocalHarness>,
    lead: &Caller,
    prompt: &str,
    run_ids: &Arc<Mutex<Vec<String>>>,
) -> (i64, Caller) {
    let t = h
        .delegate(lead, &DelegateArgs::new("codex", prompt))
        .await
        .unwrap();
    let tid = h
        .await_task(lead, &t, 20_000)
        .await
        .unwrap()
        .thread_id
        .unwrap();
    let run_id = run_ids.lock().unwrap().last().cloned().unwrap();
    // Test tools are exercised after the fake provider completes; rebind the captured identity to
    // model a live caller while keeping production finish_run revocation intact.
    h.bind_run(&run_id, tid);
    (tid, Caller { run_id, depth: 1 })
}

/// Handoffs from two agents wait in the recipient's inbox and start its next turn, in order, once; a stage has one owner,
/// an agent cannot hand to itself or to another chat, and a caller at the depth cap hands nothing on.
#[tokio::test]
async fn a_handoff_starts_the_recipients_next_turn_in_order_and_once() {
    let (h, seen, _, run_ids) = spy_harness();
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let (ta, a) = child_of(&h, &lead, "Check A", &run_ids).await;
    let (tb, b) = child_of(&h, &lead, "Check B", &run_ids).await;
    let lead_thread = h.inbox(&lead).await.unwrap().thread_id;
    h.handoff(&lead, ta, "build", "first: build it")
        .await
        .unwrap();
    h.handoff(&b, ta, "", "second: also lint").await.unwrap();
    let v = h.inbox(&a).await.unwrap();
    assert_eq!(
        v.pending
            .iter()
            .map(|x| x.body.as_str())
            .collect::<Vec<_>>(),
        ["first: build it", "second: also lint"]
    );
    assert!(
        v.team.iter().any(|t| t.thread_id == lead_thread)
            && v.team.iter().any(|t| t.thread_id == tb),
        "the lead and the sibling are on the team: {:?}",
        v.team
    );
    // One owner per stage: ta owns "build".
    let e = h
        .handoff(&lead, tb, "build", "same work")
        .await
        .unwrap_err();
    assert!(e.to_string().contains("already has an owner"), "{e}");
    assert!(h.inbox(&b).await.unwrap().pending.is_empty());
    // Not to yourself, not to another chat, not to nobody.
    assert!(h
        .handoff(&a, ta, "", "me")
        .await
        .unwrap_err()
        .to_string()
        .contains("yourself"));
    let other = Caller {
        run_id: "lead-z".into(),
        depth: 0,
    };
    let (tz, _) = child_of(&h, &other, "Elsewhere", &run_ids).await;
    let e = h.handoff(&lead, tz, "", "stranger").await.unwrap_err();
    assert!(e.to_string().contains("not an agent of this chat"), "{e}");
    assert!(h.handoff(&lead, 99_999, "", "nobody").await.is_err());
    // The depth cap, as \`thread_message\` keeps it; below it, the same call goes through.
    let deep = Caller {
        run_id: "lead-a".into(),
        depth: DEFAULT_MAX_DEPTH,
    };
    let e = h.handoff(&deep, ta, "", "deeper").await.unwrap_err();
    assert!(matches!(e, HarnessError::DepthCap(_)), "{e}");

    // The next turn of ta carries both, oldest first; the turn after carries neither.
    let turns_before = seen.lock().unwrap().len();
    let m = h.thread_message(&lead, ta, "go").await.unwrap();
    h.await_task(&lead, &m, 20_000).await.unwrap();
    let p = seen.lock().unwrap()[turns_before].clone();
    let at = |w: &str| p.find(w).unwrap_or_else(|| panic!("{w} missing in {p}"));
    assert!(
        at("first: build it") < at("second: also lint") && at("second: also lint") < at("go"),
        "{p}"
    );
    let m = h.thread_message(&lead, ta, "again").await.unwrap();
    h.await_task(&lead, &m, 20_000).await.unwrap();
    let p2 = seen.lock().unwrap()[turns_before + 1].clone();
    assert!(
        p2.contains("again") && !p2.contains("first: build it"),
        "delivered once: {p2}"
    );
    let v = h.inbox(&a).await.unwrap();
    assert!(v.pending.is_empty());
    assert_eq!(v.delivered.len(), 2);
}

/// System design slice 7: a handoff is a step of the caller's turn, so the lead's next turn sending the same one after a
/// cut gets the first one's id and the recipient has it once.
#[tokio::test]
async fn the_next_turns_same_handoff_is_not_sent_again() {
    let (h, _, _, run_ids) = spy_harness();
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let (ta, a) = child_of(&h, &lead, "Check A", &run_ids).await;
    let first = h.handoff(&lead, ta, "", "build it").await.unwrap();
    h.bind_run("lead-b", h.inbox(&lead).await.unwrap().thread_id);
    let next = Caller {
        run_id: "lead-b".into(),
        depth: 0,
    };
    assert_eq!(h.handoff(&next, ta, "", "build it").await.unwrap(), first);
    assert_eq!(h.inbox(&a).await.unwrap().pending.len(), 1);
}

/// A turn whose CLI refuses the prompt gives its delivery back: the handoffs wait for the next turn instead of being lost.
#[tokio::test]
async fn a_turn_that_fails_to_start_does_not_consume_the_handoffs() {
    let (h, seen, fail, run_ids) = spy_harness();
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let (ta, a) = child_of(&h, &lead, "Check A", &run_ids).await;
    h.handoff(&lead, ta, "", "do not lose me").await.unwrap();
    fail.store(true, std::sync::atomic::Ordering::SeqCst);
    let m = h.thread_message(&lead, ta, "try").await.unwrap();
    let r = h.await_task(&lead, &m, 20_000).await.unwrap();
    assert_eq!(r.status, TaskStatus::Failed);
    assert_eq!(h.inbox(&a).await.unwrap().pending.len(), 1, "still waiting");
    fail.store(false, std::sync::atomic::Ordering::SeqCst);
    let n = seen.lock().unwrap().len();
    let m = h.thread_message(&lead, ta, "retry").await.unwrap();
    h.await_task(&lead, &m, 20_000).await.unwrap();
    assert!(seen.lock().unwrap()[n].contains("do not lose me"));
    assert!(h.inbox(&a).await.unwrap().pending.is_empty());
}

/// \`handoff\` and \`inbox\` are tools of the server (every agent has them, a lead or not), keep the depth cap, and cross
/// the socket with the same answers and refusals.
#[tokio::test]
async fn handoff_and_inbox_work_through_the_server_and_the_socket() {
    let (h, _, _, run_ids) = spy_harness();
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, v) = call(&c, "inbox", json!({})).await;
    assert!(ok, "{v}");
    assert_eq!(v["pending"], json!([]));
    let (ok, v) = call(&c, "handoff", json!({"to": 99999, "body": "x"})).await;
    assert!(!ok && v.to_string().contains("no longer exists"), "{v}");
    let deep = client(Arc::new(h.clone()), DEFAULT_MAX_DEPTH).await;
    let (ok, v) = call(&deep, "handoff", json!({"to": 1, "body": "x"})).await;
    assert!(!ok && v.to_string().contains("depth"), "{v}");

    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-inbox-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    let s = serve(path, hd).await;
    let lead = Caller {
        run_id: "lead-s".into(),
        depth: 0,
    };
    let (ta, a) = child_of(&h, &lead, "Check A", &run_ids).await;
    let id = s.handoff(&lead, ta, "review", "look at it").await.unwrap();
    assert!(id > 0);
    let v = s.inbox(&a).await.unwrap();
    assert_eq!(v.pending.len(), 1);
    assert_eq!(v.pending[0].stage, "review");
    let e = s.handoff(&a, ta, "", "me").await.unwrap_err().to_string();
    assert!(e.contains("yourself"), "{e}");
}

#[tokio::test]
async fn inbox_returns_sender_outgoing_through_server_and_socket() {
    let (h, _, _, run_ids) = spy_harness();
    let lead = Caller {
        run_id: "run-d0".into(),
        depth: 0,
    };
    let (to, recipient) = child_of(&h, &lead, "Check A", &run_ids).await;
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, sent) = call(&c, "handoff", json!({"to": to, "body": "status"})).await;
    assert!(ok, "{sent}");
    let id = sent["handoff_id"].as_i64().unwrap();
    let (ok, v) = call(&c, "inbox", json!({})).await;
    assert!(ok, "{v}");
    assert_eq!(v["outgoing"][0]["id"], id);
    assert_eq!(v["outgoing"][0]["state"], "pending");

    let path = std::env::temp_dir().join(format!("so-{}.sock", std::process::id()));
    let socket = serve(path, Arc::new(h.clone())).await;
    assert!(socket.inbox(&recipient).await.unwrap().outgoing.is_empty());
    let v = socket.inbox(&lead).await.unwrap();
    assert_eq!(
        (v.outgoing[0].id, v.outgoing[0].state.as_str()),
        (id, "pending")
    );
    let task = h.thread_message(&lead, to, "start").await.unwrap();
    h.await_task(&lead, &task, 20_000).await.unwrap();
    let v = socket.inbox(&lead).await.unwrap();
    assert_eq!(
        (v.outgoing[0].id, v.outgoing[0].state.as_str()),
        (id, "delivered")
    );
    let (ok, v) = call(&c, "inbox", json!({})).await;
    assert!(ok, "{v}");
    assert_eq!(v["outgoing"][0]["state"], "delivered");
}

/// Wave 28: `delegate` takes an AI teammate's id instead of an agent, and `seqd mcp`'s socket carries it. The local harness
/// has no teammates (they live in the app), so it says so: that answer can only come from a teammate that crossed the socket.
#[tokio::test]
async fn a_teammate_named_in_delegate_crosses_the_socket() {
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let (tx, _log) = tokio::sync::mpsc::unbounded_channel();
    let h = LocalHarness::with_log(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        fake_spawner(),
        DEFAULT_MAX_DEPTH,
        tx,
    );
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-mate-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("h.sock");
    let hd: Arc<dyn Harness> = Arc::new(h);
    let s = serve(path, hd).await;
    let c = client(Arc::new(s), 0).await;
    let (ok, why) = call(
        &c,
        "delegate",
        json!({"teammate": "juniper", "prompt": "Tag the release"}),
    )
    .await;
    assert!(
        !ok && why.as_str().unwrap().contains("AI teammates run in the"),
        "{why}"
    );
    // The negative control: the same call with an agent and no teammate is not answered with it.
    let (_, other) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "Tag the release"}),
    )
    .await;
    assert!(!other.to_string().contains("AI teammates"), "{other}");
}

/// Wave 43: a run that is not an AI teammate's has no memory of its own; the tool says so and nothing is written to the
/// shared memory instead.
#[tokio::test]
async fn teammate_memory_is_refused_outside_a_teammate_run() {
    let h = harness(Decision::Allow, Arc::default());
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, v) = call(
        &c,
        "teammate_memory",
        json!({"action":"add","text":"Ana likes short answers","scope":"global"}),
    )
    .await;
    assert!(!ok);
    assert!(
        v.as_str()
            .unwrap_or_default()
            .contains("only an AI teammate"),
        "{v}"
    );
    let (_, all) = call(&c, "memory_read", json!({"query":""})).await;
    assert_eq!(all, json!([]));
}

// ---------------------------------------------------------------------------------------------------------------
// Oct 26 stall: the person gives the harness an instruction file and a project and walks away. A lead fanned out
// twelve sub-agents, each asked the person a question, every `await` came back "running" while those questions
// waited, and the lead ended its turn with tasks still open.

/// Walk away and come back to it done: a fake lead reads `instructions.md` in a project, plans, fans out one sub-agent
/// per task (four run at once, each asks the person, who answers slowly), joins them with short await timeouts, runs
/// the tests and applies the result. Every await ends `done`: time a task spends waiting on the person or queued never
/// counts against it. Negative control: a task that is working (not waiting) still times out as running, waiting on
/// nothing.
#[tokio::test]
async fn instruction_file_and_project_run_to_done_without_stopping() {
    let _project = tempfile::Builder::new()
        .prefix("seq-walkaway-")
        .tempdir()
        .unwrap();
    let project = _project.path().to_path_buf();
    let tasks_md: String = (0..12)
        .map(|i| format!("- review src/file{i}.rs\n"))
        .collect();
    std::fs::write(
        project.join("instructions.md"),
        format!(
            "# Goal\nReview every file, run the tests, apply the fixes.\n\n## Tasks\n{tasks_md}"
        ),
    )
    .unwrap();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let a2 = asked.clone();
    // The person answers each question after 300 ms. The 14th, the execution step's (the lead's own approve is the
    // 13th), waits until the test answers it, once the lead's await has outlived its own timeout.
    let answer_last = Arc::new(tokio::sync::Notify::new());
    let last = answer_last.clone();
    let approver: Approver = Arc::new(move |a: ApprovalAsk| {
        let n = {
            let mut q = a2.lock().unwrap();
            q.push(a.run_id.clone());
            q.len()
        };
        let last = last.clone();
        async move {
            if n == 14 {
                last.notified().await;
            } else {
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
            Decision::Allow
        }
        .boxed()
    });
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let h = LocalHarness::with_team_limit(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        fake_spawner(),
        DEFAULT_MAX_DEPTH,
        tx,
        4,
    );
    let lead = client(Arc::new(h.clone()), 0).await;
    let mut steps = vec![];
    // Read the instructions and plan.
    let md = std::fs::read_to_string(project.join("instructions.md")).unwrap();
    let todo: Vec<&str> = md.lines().filter_map(|l| l.strip_prefix("- ")).collect();
    assert_eq!(todo.len(), 12);
    // Changed contract (ticket 1556): "workspace" needs a workspace to write into; "agent" files the plan at the lead's
    // own place.
    let (ok, _) = call(
        &lead,
        "memory_write",
        json!({"scope": "agent", "key": "plan", "body": todo.join("; ")}),
    )
    .await;
    assert!(ok);
    steps.push("plan");
    // A further delegate is refused while the team is full, so the lead fans out four at a time and joins each batch.
    for batch in todo.chunks(4) {
        let mut open = vec![];
        for t in batch {
            let (ok, v) = call(
                &lead,
                "delegate",
                json!({"agent": "codex", "prompt": format!("approve: {t}")}),
            )
            .await;
            assert!(ok, "{v}");
            open.push(v["task_id"].as_str().unwrap().to_string());
        }
        for t in &open {
            let (_, r) = call(&lead, "await", json!({"task_id": t, "timeout_ms": 2_000})).await;
            assert_eq!(r["status"], "done", "await stopped with a task open: {r}");
        }
    }
    steps.push("fan-out joined");
    assert_eq!(
        asked.lock().unwrap().len(),
        12,
        "every question reached the person"
    );
    let (_, v) = call(
        &lead,
        "approve",
        json!({"tool_name": "Bash", "input": {"command": "cargo test"}}),
    )
    .await;
    assert_eq!(v["behavior"], "allow");
    assert_eq!(asked.lock().unwrap().len(), 13, "the lead's approve asked");
    steps.push("tests");
    let (_, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "approve: apply the fixes"}),
    )
    .await;
    // Wait until the approval is actually pending: process startup time is not approval wait time.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while asked.lock().unwrap().len() < 14 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the execution approval was never requested");
    // The person takes longer than the whole await timeout: had their time counted, await would be back by then.
    const AWAIT_MS: u64 = 2_000;
    let joined = call(
        &lead,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": AWAIT_MS}),
    );
    tokio::pin!(joined);
    let early = tokio::time::timeout(
        std::time::Duration::from_millis(AWAIT_MS + 500),
        &mut joined,
    )
    .await;
    assert!(
        early.is_err(),
        "await came back while the person was still answering: {early:?}"
    );
    answer_last.notify_one();
    let (_, r) = joined.await;
    assert_eq!(r["status"], "done", "{r}");
    steps.push("execution");
    assert_eq!(steps, ["plan", "fan-out joined", "tests", "execution"]);
    let (_, list) = call(&lead, "threads", json!({})).await;
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .all(|t| t["status"] == "done"),
        "nothing left open: {list}"
    );
    // Negative control: a sub-agent that keeps working is reported running, waiting on nothing.
    let (_, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "hold this"}),
    )
    .await;
    let (_, r) = call(
        &lead,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": 100}),
    )
    .await;
    assert_eq!(r["status"], "running");
    assert!(r.get("waiting_on").is_none(), "{r}");
    let _ = std::fs::remove_dir_all(&project);
}

// ---------------------------------------------------------------------------------------------------------------
// Token budgets (Oct 26, lean agents). Every turn pays for the preamble, the server's instructions and the tool
// list; these hold them under a budget per scenario so a wordy edit shows up as a failing test, not a slow agent.

fn tokens(s: &str) -> usize {
    sequence_core::context::estimate_tokens(s)
}

/// Prompt size per scenario: what a turn in a one-to-one chat, a group chat and a project starts with stays small,
/// and the tool list every agent loads (names, descriptions, schemas) stays under its budget. Lean by default (polish
/// wave 1, `docs/reviews/harness-bytes-after.json`): the ceilings sit just above what each scenario measures, so a wordy
/// edit fails here.
#[tokio::test]
async fn prompt_sizes_stay_under_budget_per_scenario() {
    use sequence_core::context::{brief_in, preamble, preamble_with, Setting};
    // Polish 1.2: a turn's preamble is its role lines (Claude, and every resumed turn); the first turn of a Codex or ACP
    // session also carries the tools note. Both were one 520-token ceiling when every turn carried the note.
    const PREAMBLE_BUDGET: usize = 45;
    // Changed contract (ticket 585): was 105; the note gained the verify clause ("await and verify each result before
    // building on it"), 7 tokens.
    const NOTED_PREAMBLE_BUDGET: usize = 109;
    for (setting, role) in [
        (Setting::Chat, None),
        (
            Setting::Group,
            Some("You review the diff the others write."),
        ),
        (Setting::Project, None),
    ] {
        let p = preamble(Some(&brief_in(setting, role)));
        assert!(
            tokens(&p) <= PREAMBLE_BUDGET,
            "{setting:?} preamble is {} tokens",
            tokens(&p)
        );
        let first = preamble_with(true, Some(&brief_in(setting, role)));
        assert!(
            tokens(&first) <= NOTED_PREAMBLE_BUDGET,
            "{setting:?} first-turn preamble is {} tokens",
            tokens(&first)
        );
    }
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h), 0).await;
    let ins = c
        .peer_info()
        .and_then(|i| i.instructions.clone())
        .unwrap_or_default();
    // The tools note, once per server (polish 1.2), under a ceiling of its own. Changed contract (ticket 585): was 62,
    // now 67 measured with the verify clause; the slack the ceiling kept stays two tokens.
    const INSTRUCTIONS_BUDGET: usize = 69;
    assert!(
        tokens(&ins) <= INSTRUCTIONS_BUDGET,
        "instructions are {} tokens",
        tokens(&ins)
    );
    let tools = c.list_all_tools().await.unwrap();
    let listed = serde_json::to_string(&tools).unwrap();
    // A lead on a host with no browser or screen (`seqd brief`): was 6,000 tokens for every run's sixteen tools.
    // Changed contract (mainplane T5): every run lists `run_search` and `run_read` (86 tokens together at this
    // head). Ceilings sit just above the new measurements; a wordy edit still fails.
    // Changed contract (lane C): `repo` joined the always-listed tools (~95 tokens of schema in every non-DM list);
    // every ceiling in this test moved up by it and sits just above the new measurement.
    // Changed contract (mem360): the `memory` scope doc says workspace and team are the shared brain, not a
    // project note — 27 tokens in every list that carries `memory` (all of them in this test); every ceiling
    // moved up by it and sits just above its new measurement (1,319 here). `delegate` now carries the child title
    // field, twelve schema tokens here; the ceiling sits just above the new measurement (1,357); the wording now also tells the agent that delegate, not empty thread_child, starts work.
    const TOOL_LIST_BUDGET: usize = 1_360;
    assert!(
        tokens(&listed) <= TOOL_LIST_BUDGET,
        "tool list is {} tokens",
        tokens(&listed)
    );
    // The app's lead and a child at the depth cap there, each under a ceiling of its own. Lean by default (the owner's
    // rule, `docs/reviews/harness-bytes-after-lazy.json`): neither lists `browser` or `computer` until the person
    // switches them on (`ToolSwitches`), so the ceilings came down from 1,700 and 1,020 to just above what each
    // measures without them; switched on, both sit under the ceilings they had (never raised).
    let app = Caps {
        ask_tools: false,
        browser: false,
        computer: false,
        teammate: false,
        worktree: false,
        dm: false,
        chats: false,
        team: false,
        brain: false,
        corpus: false,
        research: false,
        preview: false,
        routine: false,
        actions: false,
        read_only: false,
    };
    let on = Caps {
        browser: true,
        computer: true,
        ..app
    };
    // Changed contract (W2): the `artifact` id takes a local page's path, shown in Nova's own Preview (a
    // run said it had no browser); 3 to 7 tokens in every list. The ceilings that held no room sit just above it.
    // Changed contract: the one `browser` tool became eight `browser_*` tools under a cap of
    // their own (2,560 bytes, tests/browser.rs); with the browser on, 2,315 and 1,588 measured, ceilings just above.
    for (who, caps, depth, budget) in [
        ("app lead", app, 0, 1_360),
        ("app child at the cap", app, DEFAULT_MAX_DEPTH, 625),
        ("app lead, browser and screen switched on", on, 0, 2_325),
        (
            "app child at the cap, browser and screen switched on",
            on,
            DEFAULT_MAX_DEPTH,
            1_600,
        ),
        // With both off the run may ask for them (`request_tools`). The one small tool fits
        // under the ceilings the list had without it; browser and computer themselves stay out until approved.
        (
            "app lead, may ask for browser and screen",
            Caps {
                ask_tools: true,
                ..app
            },
            // Changed contract (ticket 59): 1,130, was 1,120. The `memory` tool says how to search ("query is 3 to 6
            // keywords, include synonyms", 11 tokens) because an agent's search now matches any word; this scenario
            // measured 1,128 with it. The other ceilings above still hold.
            0,
            1_400,
        ),
        (
            "app child at the cap, may ask",
            Caps {
                ask_tools: true,
                ..app
            },
            DEFAULT_MAX_DEPTH,
            626,
        ),
        // Ticket 80: the lead in the person's own chat lists the read-only `chats` tool (113 tokens), a scenario with a
        // ceiling of its own just above the 1,268 it measured; the scenarios above (no `chats`) keep theirs.
        (
            "app lead in the person's own chat",
            Caps {
                chats: true,
                ask_tools: true,
                ..app
            },
            0,
            1_510,
        ),
        // Ticket 85: where the host has the person's imported history, that lead also lists `query_user_brain` (203
        // tokens), a scenario with a ceiling of its own just above the 1,471 it measured; the scenarios above keep theirs.
        (
            "app lead in the person's own chat, with their history",
            Caps {
                chats: true,
                ask_tools: true,
                brain: true,
                ..app
            },
            0,
            1_710,
        ),
        // Where the host keeps a corpus, that lead also lists `corpus` (152 tokens), a scenario with a ceiling of
        // its own just above the 1,699 it measured; the scenarios above (no `corpus`) keep theirs.
        (
            "app lead in the person's own chat, with a corpus",
            Caps {
                chats: true,
                ask_tools: true,
                brain: true,
                corpus: true,
                ..app
            },
            0,
            1_865,
        ),
    ] {
        let c = client(Arc::new(Capable(caps)), depth).await;
        let listed = serde_json::to_string(&c.list_all_tools().await.unwrap()).unwrap();
        println!(
            "{who}: tool list is {} tokens (ceiling {budget})",
            tokens(&listed)
        );
        assert!(
            tokens(&listed) <= budget,
            "{who}: tool list is {} tokens",
            tokens(&listed)
        );
    }
    // Polish 3.1: the app's lead in a git project lists `worktree` too (102 tokens when added), a scenario with a ceiling
    // of its own just above what it measured with the browser and the screen on. Changed contract (ticket 60): 1,810, was
    // 1,780; the `memory` tool takes `aliases` (a sentence in its description and one optional field), which every
    // scenario that lists it pays: 1,113 (ceiling 1,120, unchanged), 434 (was under 420, now 436), 1,705, 1,026, 1,155
    // and 1,806 measured. Changed contract (lane BR1): the eight browser tools, 2,415 measured.
    let git = Caps {
        worktree: true,
        ..on
    };
    let c = client(Arc::new(Capable(git)), 0).await;
    let listed = serde_json::to_string(&c.list_all_tools().await.unwrap()).unwrap();
    assert!(
        tokens(&listed) <= 2_425,
        "app lead in a git project: tool list is {} tokens",
        tokens(&listed)
    );
    // The thread-scoped surface (ticket 1053: the merged `sequence` tools a run in a thread pays) is pinned here too,
    // the hole the merge slipped past the ceilings above. A read-only scope lists the reads alone (PR 1304). The slim
    // pass on the thread tools' descriptions and field docs measured 2,025, 1,312, 1,423 and 710; the whereami tool (workspace
    // contract W2) adds 47 to each scope that lists the thread tools (2,157 lead in a thread). Contract change (agents'
    // settings tools): settings_read and settings_change, slimmed, add 232 to a writer and 48 to a read-only
    // scope: 2,389, 1,683, 1,633 and 928 measured.
    // Contract change (docs/genui-plan.md slice 4): a card may be a form, so thread_post lists `fields`, slimmed; it adds
    // 30 to a writer and nothing to a read-only scope: 2,419 and 1,717 measured.
    // Contract change (docs/genui-plan.md slice 7a): goal_set, a write, slimmed, adds 118 to a writer and nothing to a
    // read-only scope: 2,537 and 1,836 measured.
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(
        sequence_core::Store::open(dir.path().join("s.db")).unwrap(),
    ));
    let thread_id = store
        .lock()
        .unwrap()
        .create_thread("t", "claude", None)
        .unwrap();
    for (who, read_only, depth, budget) in [
        ("app lead in a thread", false, 0, 2_590),
        (
            "app child at the cap in a thread",
            false,
            DEFAULT_MAX_DEPTH,
            // Changed contract: the delegate wording and the `artifact` page path landed together; 1,856 measured.
            1_860,
        ),
        ("read-only lead in a thread", true, 0, 1_675),
        (
            "read-only child at the cap in a thread",
            true,
            DEFAULT_MAX_DEPTH,
            941,
        ),
    ] {
        let scope = sequence_core::threadtools::Scope {
            thread_id,
            pilot: "claude".into(),
            read_only,
            on_its_own: false,
        };
        let thread = thread::ThreadServer::new(store.clone(), scope);
        let (a, b) = tokio::io::duplex(1 << 16);
        let server = HarnessServer::new(
            Arc::new(Capable(app)),
            Caller {
                run_id: format!("thr-d{depth}-ro{read_only}"),
                depth,
            },
            DEFAULT_MAX_DEPTH,
        )
        .with_thread(thread);
        tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
        let c = C.serve(b).await.unwrap();
        let listed = serde_json::to_string(&c.list_all_tools().await.unwrap()).unwrap();
        println!(
            "{who}: tool list is {} tokens (ceiling {budget})",
            tokens(&listed)
        );
        assert!(
            tokens(&listed) <= budget,
            "{who}: tool list is {} tokens",
            tokens(&listed)
        );
    }
    // The note maps tools to when they fit and leaves the choice to the agent: no rulebook of MUSTs.
    assert!(!ins.contains("MUST"), "{ins}");
    assert!(
        ins.contains("Size the task first") && ins.contains("no sub-agents"),
        "{ins}"
    );
}

/// The workspace contract (W2): a run in a thread gets the environment notice (who and where it is, its tools by name),
/// the rules and the where-you-are card after the tools note in the server's instructions, byte-identical in front of the
/// card from turn to turn; the `whereami` tool returns the same card; a run with no thread gets the note alone.
#[tokio::test]
async fn a_thread_runs_instructions_carry_the_rules_and_the_card_and_whereami_returns_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(
        sequence_core::Store::open(dir.path().join("s.db")).unwrap(),
    ));
    let (lead, side) = {
        let s = store.lock().unwrap();
        let lead = s
            .create_thread_as("site-launch", "claude", None, "project", None)
            .unwrap();
        let side = s
            .create_thread_as("signup-form", "claude", Some(lead), "member", None)
            .unwrap();
        (lead, side)
    };
    async fn run(
        store: &Arc<Mutex<sequence_core::Store>>,
        thread: i64,
    ) -> rmcp::service::RunningService<rmcp::RoleClient, C> {
        let scope = sequence_core::threadtools::Scope {
            thread_id: thread,
            pilot: "claude".into(),
            read_only: false,
            on_its_own: false,
        };
        let (a, b) = tokio::io::duplex(1 << 16);
        let server = HarnessServer::new(
            Arc::new(harness(Decision::Allow, Arc::default())),
            Caller {
                run_id: format!("wai-{thread}"),
                depth: 0,
            },
            DEFAULT_MAX_DEPTH,
        )
        .with_thread(thread::ThreadServer::new(store.clone(), scope));
        tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
        C.serve(b).await.unwrap()
    }
    let ins = |c: &rmcp::service::RunningService<rmcp::RoleClient, C>| {
        c.peer_info()
            .and_then(|i| i.instructions.clone())
            .unwrap_or_default()
    };
    let c1 = run(&store, side).await;
    let first = ins(&c1);
    let note = sequence_core::context::HARNESS_TOOLS_NOTE;
    let rules = sequence_core::whereami::RULES;
    assert!(
        first.starts_with(note),
        "the tools note stays first: {first}"
    );
    // The environment notice sits between the note and the rules: who and where the agent is, and its tools by name.
    let notice_at = note.len() + 2;
    assert!(
        first[notice_at..].starts_with("You are claude, an agent in a thread in Sequence Nova"),
        "{first}"
    );
    let rules_end = first.find(rules).expect("the rules follow the notice") + rules.len();
    let stable = &first[..rules_end];
    let card = first[stable.len()..].trim_start();
    let notice = &first[notice_at..rules_end - rules.len()];
    assert!(
        first.len() <= stable.len() + 2 + sequence_core::whereami::CARD_MAX,
        "the whole instructions stay at the stable text + one card: {} bytes",
        first.len()
    );
    // It names exactly the tools this run lists (Claude reads these as the server's instructions).
    let mut named: Vec<String> = vec![];
    for line in notice.lines() {
        if let Some(rest) = line.strip_prefix("- ") {
            named.push(rest.split(':').next().unwrap().to_string());
        } else if let Some(rest) = line.strip_prefix("Also: ") {
            named.extend(rest.trim_end_matches('.').split(", ").map(String::from));
        }
    }
    named.sort();
    let mut served: Vec<String> = c1
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    served.sort();
    assert_eq!(named, served, "{notice}");
    assert!(card.starts_with("Where you are:"), "{first}");
    assert!(
        card.len() <= sequence_core::whereami::CARD_MAX,
        "{} bytes",
        card.len()
    );
    assert!(
        card.contains("- place: thread \"signup-form\" in site-launch"),
        "{card}"
    );
    assert!(card.contains("- mode: asks before acting"), "{card}");
    // The tool answers with the same card plus the live sibling line the session-start instructions omit.
    let (ok, v) = call(&c1, "whereami", json!({})).await;
    assert!(ok, "{v}");
    let tool_card = v["card"].as_str().unwrap();
    assert!(tool_card.contains(card), "{v}");
    assert!(
        tool_card.contains("- other sessions here:"),
        "the on-demand card still lists siblings: {v}"
    );
    // A new sibling no longer changes the instructions: they are fixed once the session starts, and a
    // volatile sibling line would break provider prompt-cache prefixes on the next session.
    store
        .lock()
        .unwrap()
        .create_thread_as("billing", "claude", Some(lead), "member", None)
        .unwrap();
    let second = ins(&run(&store, side).await);
    assert_eq!(first, second);
    // No thread, no card.
    let bare = client(Arc::new(harness(Decision::Allow, Arc::default())), 0).await;
    assert!(!ins(&bare).contains("Where you are:"));
}

/// Session-init instructions (Claude MCP `instructions` and Codex `developerInstructions`) omit the
/// volatile sibling list so creating or renaming an unrelated sibling thread never busts provider
/// prompt caches; the on-demand `whereami` tool still reports live sibling sessions.
#[tokio::test]
async fn static_session_instructions_stay_identical_when_sibling_threads_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Mutex::new(
        sequence_core::Store::open(dir.path().join("s.db")).unwrap(),
    ));
    let (lead, side) = {
        let s = store.lock().unwrap();
        let lead = s
            .create_thread_as("site-launch", "claude", None, "project", None)
            .unwrap();
        let side = s
            .create_thread_as("signup-form", "claude", Some(lead), "member", None)
            .unwrap();
        (lead, side)
    };
    let scope = sequence_core::threadtools::Scope {
        thread_id: side,
        pilot: "claude".into(),
        read_only: false,
        on_its_own: false,
    };
    let open = |store: &Arc<Mutex<sequence_core::Store>>,
                scope: sequence_core::threadtools::Scope| {
        let store = store.clone();
        async move {
            let (a, b) = tokio::io::duplex(1 << 16);
            let server = HarnessServer::new(
                Arc::new(harness(Decision::Allow, Arc::default())),
                Caller {
                    run_id: format!("cache-{}", scope.thread_id),
                    depth: 0,
                },
                DEFAULT_MAX_DEPTH,
            )
            .with_thread(thread::ThreadServer::new(store, scope));
            tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
            C.serve(b).await.unwrap()
        }
    };
    let ins = |c: &rmcp::service::RunningService<rmcp::RoleClient, C>| {
        c.peer_info()
            .and_then(|i| i.instructions.clone())
            .unwrap_or_default()
    };

    let c1 = open(&store, scope.clone()).await;
    let first_mcp = ins(&c1);
    let first_codex = {
        let s = store.lock().unwrap();
        seq_mcp::environment_text(&s, &scope, Caps::default(), 0, Some(false))
    };
    assert!(
        !first_mcp.contains("- other sessions here:"),
        "static MCP instructions must omit volatile sibling list: {first_mcp}"
    );
    assert!(
        !first_codex.contains("- other sessions here:"),
        "static developerInstructions must omit volatile sibling list: {first_codex}"
    );

    let sibling = store
        .lock()
        .unwrap()
        .create_thread_as("billing", "claude", Some(lead), "member", None)
        .unwrap();
    let c2 = open(&store, scope.clone()).await;
    assert_eq!(
        first_mcp,
        ins(&c2),
        "creating a sibling thread must not change MCP instructions"
    );
    let after_create_codex = {
        let s = store.lock().unwrap();
        seq_mcp::environment_text(&s, &scope, Caps::default(), 0, Some(false))
    };
    assert_eq!(
        first_codex, after_create_codex,
        "creating a sibling thread must not change developerInstructions"
    );

    store
        .lock()
        .unwrap()
        .rename_thread(sibling, "invoicing")
        .unwrap();
    let c3 = open(&store, scope.clone()).await;
    assert_eq!(
        first_mcp,
        ins(&c3),
        "renaming a sibling thread must not change MCP instructions"
    );
    let after_rename_codex = {
        let s = store.lock().unwrap();
        seq_mcp::environment_text(&s, &scope, Caps::default(), 0, Some(false))
    };
    assert_eq!(
        first_codex, after_rename_codex,
        "renaming a sibling thread must not change developerInstructions"
    );

    // On-demand `whereami` still reports live sibling titles.
    let (ok, v) = call(&c3, "whereami", json!({})).await;
    assert!(ok, "{v}");
    let card = v["card"].as_str().unwrap_or_default();
    assert!(
        card.contains("invoicing"),
        "whereami sees renamed sibling: {card}"
    );
}

/// The session-start card stays byte-stable for the provider's prompt cache, so it no longer names
/// sibling sessions; a delegated helper hears them once, in its task prompt. A plain `seqd brief`
/// helper has no thread scope whose `thread list` could find them: that lists the helper's own
/// children, not the lead's.
#[tokio::test]
async fn a_delegated_helpers_task_prompt_names_its_sibling_sessions() {
    let (h, seen, _, run_ids) = spy_harness();
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let (_ta, _a) = child_of(&h, &lead, "Check A", &run_ids).await;
    let n = seen.lock().unwrap().len();
    let t = h
        .delegate(&lead, &DelegateArgs::new("codex", "Check B"))
        .await
        .unwrap();
    let done = h.await_task(&lead, &t, 20_000).await.unwrap();
    assert_eq!(done.status, TaskStatus::Done, "{done:?}");
    let prompt = seen.lock().unwrap()[n].clone();
    let (sibling, task) = (prompt.find("Check A"), prompt.find("Check B"));
    assert!(
        matches!((sibling, task), (Some(s), Some(t)) if s < t),
        "the task prompt names the sibling sessions before the task: {prompt}"
    );
    assert!(
        prompt.contains("lead-a"),
        "the lead's own session is named too: {prompt}"
    );
}

/// The child's identity is known before its CLI starts: the spawner sees the run id of the child's own thread and the
/// next depth, on the first turn and on a later `thread_message` turn. A spawner that refuses leaves no thread behind.
#[tokio::test]
async fn the_spawner_gets_the_childs_own_run_id_and_depth_and_a_refusal_leaves_no_thread() {
    let seen: Arc<Mutex<Vec<(String, u32)>>> = Arc::default();
    let refuse = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let spawner: Spawner = {
        let (seen, refuse, inner) = (seen.clone(), refuse.clone(), fake_spawner());
        Arc::new(move |sp: Spawn| {
            seen.lock().unwrap().push((sp.run_id.clone(), sp.depth));
            if refuse.load(std::sync::atomic::Ordering::SeqCst) {
                return async { Err("no such account".to_string()) }.boxed();
            }
            inner(sp)
        })
    };
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let h = LocalHarness::new(
        sequence_core::Store::memory_db().unwrap(),
        approver,
        spawner,
        DEFAULT_MAX_DEPTH,
    );
    let lead = Caller {
        run_id: "lead".into(),
        depth: 1,
    };
    let t = h
        .delegate(&lead, &DelegateArgs::new("claude", "first"))
        .await
        .unwrap();
    let thread = h
        .await_task(&lead, &t, 10_000)
        .await
        .unwrap()
        .thread_id
        .unwrap();
    let m = h.thread_message(&lead, thread, "again").await.unwrap();
    h.await_task(&lead, &m, 10_000).await.unwrap();
    let seen_runs = seen.lock().unwrap().clone();
    assert_eq!(seen_runs.len(), 2);
    assert!(seen_runs.iter().all(|(run_id, depth)| {
        sequence_core::runs::thread_id_from_run_id(run_id) == Some(thread) && *depth == 2
    }));
    assert_ne!(
        seen_runs[0].0, seen_runs[1].0,
        "each turn has a unique run id"
    );

    refuse.store(true, std::sync::atomic::Ordering::SeqCst);
    let err = h
        .delegate(&lead, &DelegateArgs::new("claude", "never starts"))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("no such account"), "{err}");
    let left: Vec<_> = h
        .threads(&lead)
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.thread_id)
        .collect();
    assert_eq!(
        left,
        vec![thread],
        "the refused child's thread was taken back"
    );
}

/// Per-run secret (agent-loop slice 6): a registered run answers only requests that carry its secret. A run with none registered is as before.
#[tokio::test]
async fn a_run_with_a_secret_answers_only_requests_that_carry_it() {
    let _dir = tempfile::Builder::new()
        .prefix("seqmcp-secret-")
        .tempdir()
        .unwrap();
    let dir = _dir.path().to_path_buf();
    let path = dir.join("s.sock");
    let h = harness(Decision::Allow, Arc::default());
    h.require_secret("t7-claude-1", "s3cret-token");
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    let _socket = serve(path.clone(), hd).await;
    let ask = |run: &str, token: Option<&str>| {
        let path = path.clone();
        let mut req = json!({"op":"approve","caller":{"run_id":run,"depth":0},"tool":"Bash","input":{"command":"ls"}});
        if let Some(t) = token {
            req["token"] = json!(t);
        }
        async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
            let (r, mut w) = sequence_core::ipc::connect(&path).await.unwrap();
            w.write_all(format!("{req}\n").as_bytes()).await.unwrap();
            let mut line = String::new();
            tokio::io::BufReader::new(r)
                .read_line(&mut line)
                .await
                .unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        }
    };
    assert!(
        ask("t7-claude-1", None).await.get("error").is_some(),
        "no token: refused"
    );
    assert!(
        ask("t7-claude-1", Some("guess"))
            .await
            .get("error")
            .is_some(),
        "wrong token: refused"
    );
    assert!(
        ask("t7-claude-1", Some("s3cret-token"))
            .await
            .get("error")
            .is_none(),
        "the right token: answered"
    );
    assert!(
        ask("t9-codex-1", None).await.get("error").is_none(),
        "a run with no secret registered is as before"
    );
}

/// Plan slice 4: `memory_read` shows a run the global notes and its own project's, never another project's. The harness
/// ignored the caller, so project A's agent could read (and be steered by) project B's private notes.
#[tokio::test]
async fn memory_read_from_project_a_never_returns_project_bs_private_note() {
    use sequence_core::store::MemoryTags;
    let s = sequence_core::Store::memory_db().unwrap();
    let ta = s
        .create_thread_as("a", "claude", None, "chat", Some("/p/a"))
        .unwrap();
    let tb = s
        .create_thread_as("b", "claude", None, "chat", Some("/p/b"))
        .unwrap();
    let note = |project: Option<&str>, key: &str, body: &str| {
        s.remember_tagged(
            "workspace",
            key,
            body,
            "t",
            &MemoryTags {
                project: project.map(str::to_string),
                ..Default::default()
            },
        )
        .unwrap();
    };
    note(
        Some("/p/b"),
        "deploy",
        "B's deploy key is in the vault named bravo",
    );
    note(Some("/p/a"), "deploy", "A deploys with make ship");
    note(None, "style", "deploy notes use plain words");
    // Changed contract (ticket 1556): reads are layered; flat notes join `mem_entries` through the one-time import
    // production runs at store open.
    s.import_memory(false).unwrap();
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let h = LocalHarness::new(s, approver, fake_spawner(), DEFAULT_MAX_DEPTH);
    h.bind_run("run-d0", ta);
    h.bind_run("run-d1", tb);
    let a = client(Arc::new(h.clone()), 0).await;
    let b = client(Arc::new(h.clone()), 1).await;
    let (_, va) = call(&a, "memory_read", json!({"query":"deploy"})).await;
    let text = va.to_string();
    assert!(
        text.contains("make ship") && text.contains("plain words"),
        "A sees its own and the global note: {text}"
    );
    assert!(!text.contains("bravo"), "A never sees B's note: {text}");
    let (_, vb) = call(&b, "memory_read", json!({"query":"deploy"})).await;
    let text = vb.to_string();
    assert!(
        text.contains("bravo") && !text.contains("make ship"),
        "{text}"
    );
}

/// A host with a browser and a screen switched off, which answers `request_tools` the way the person did.
struct Asking {
    yes: bool,
    asked: Mutex<Vec<String>>,
}
#[async_trait::async_trait]
impl Harness for Asking {
    async fn caps(&self, _: &Caller) -> Caps {
        Caps {
            ask_tools: true,
            ..Caps::default()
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
    async fn request_tool(&self, _: &Caller, tool: &str) -> Result<(), HarnessError> {
        self.asked.lock().unwrap().push(tool.to_string());
        if self.yes {
            Ok(())
        } else {
            Err(HarnessError::Failed(format!(
                "The person did not allow {tool}"
            )))
        }
    }
}

/// Browser and computer stay out of the default tool list, and a run that needs one asks
/// with `request_tools`. It is listed only for a lead on a host that has something to turn on, `browser` and `computer`
/// are not listed until then, and the person's yes and no both reach the agent. The call at the depth cap is refused in code.
#[tokio::test]
async fn a_run_asks_for_browser_or_computer_with_request_tools_and_the_answer_reaches_it() {
    let names = |c: &rmcp::service::RunningService<rmcp::RoleClient, C>| {
        let c = c.peer().clone();
        async move {
            c.list_all_tools()
                .await
                .unwrap()
                .into_iter()
                .map(|t| t.name.to_string())
                .collect::<Vec<_>>()
        }
    };
    // Listed for a lead on a host that can turn something on; the tools themselves are not.
    let yes = Arc::new(Asking {
        yes: true,
        asked: Mutex::default(),
    });
    let c = client(yes.clone(), 0).await;
    let listed = names(&c).await;
    assert!(listed.contains(&"request_tools".to_string()), "{listed:?}");
    assert!(
        !listed
            .iter()
            .any(|n| n.starts_with("browser") || n == "computer"),
        "{listed:?}"
    );
    // Not for a host with nothing to turn on, nor for a run at the depth cap.
    let none = client(Arc::new(Capable(Caps::default())), 0).await;
    assert!(!names(&none).await.contains(&"request_tools".to_string()));
    let capped = client(yes.clone(), DEFAULT_MAX_DEPTH).await;
    assert!(!names(&capped).await.contains(&"request_tools".to_string()));
    // A yes: the host was asked for exactly that tool and the agent is told it is on.
    let (ok, r) = call(&c, "request_tools", json!({"tool": "browser"})).await;
    assert!(ok, "{r}");
    assert_eq!(r["on"], "browser", "{r}");
    assert_eq!(*yes.asked.lock().unwrap(), vec!["browser".to_string()]);
    // A no: an error that says so, and the host was asked.
    let no = Arc::new(Asking {
        yes: false,
        asked: Mutex::default(),
    });
    let c = client(no.clone(), 0).await;
    let (ok, r) = call(&c, "request_tools", json!({"tool": "computer"})).await;
    assert!(!ok, "{r}");
    assert!(
        r.as_str().unwrap().contains("did not allow computer"),
        "{r}"
    );
    assert_eq!(*no.asked.lock().unwrap(), vec!["computer".to_string()]);
    // At the depth cap the tool is refused in code, and nobody is asked.
    let (ok, _) = call(&capped, "request_tools", json!({"tool": "browser"})).await;
    assert!(!ok);
    assert_eq!(yes.asked.lock().unwrap().len(), 1);
    // A host that cannot turn anything on (the default) refuses.
    let (ok, r) = call(&none, "request_tools", json!({"tool": "browser"})).await;
    assert!(!ok, "{r}");
}

/// #1051: `LocalHarness` holds no connector rows, so a connector call reaches its approver stamped
/// with no scope and no "Never ask for sends" (`connectors::stamp_scope` with no row: a send that asks), whatever the
/// asker claimed, and its card says so; any other tool's input reaches it untouched. Red before: the claimed `read`
/// scope and never-ask went to the approver as sent.
#[tokio::test]
async fn local_approve_drops_a_connector_calls_claimed_scope() {
    use sequence_core::connectors as cx;
    let seen: Arc<Mutex<Vec<ApprovalAsk>>> = Arc::new(Mutex::new(vec![]));
    let s = seen.clone();
    let approver: Approver = Arc::new(move |a: ApprovalAsk| {
        s.lock().unwrap().push(a);
        async { Decision::Deny }.boxed()
    });
    let store = sequence_core::Store::memory_db().unwrap();
    let h = LocalHarness::new(store, approver, fake_spawner(), DEFAULT_MAX_DEPTH);
    let caller = Caller {
        run_id: "r".into(),
        depth: 0,
    };
    let mut input = cx::approval_input("c-gmail", "Gmail", "send_email", &json!({"to": "x"}));
    input["scope"] = json!("read");
    input["never_ask_sends"] = json!(true);
    let d = h.approve(&caller, cx::APPROVAL_TOOL, &input).await;
    assert!(!d.allowed());
    let other = json!({"action": "write", "scope": "personal", "key": "k", "body": "b"});
    h.approve(&caller, "memory", &other).await;
    let seen = seen.lock().unwrap();
    let a = &seen[0].input;
    assert!(
        a.get("scope").is_none() && a.get("never_ask_sends").is_none(),
        "{a}"
    );
    assert_eq!(a["arguments"]["to"], "x", "{a}");
    // This harness keeps no row, so the card names the connector by its id, never the name the asker sent (changed
    // contract: it used to show the asker's "Gmail").
    assert_eq!(seen[0].label, "send_email in c-gmail (send)");
    assert_eq!(seen[1].input, other);
}

/// `thread stop` needs a thread id, reaches the harness's `thread_stop` over MCP and over the socket, and a harness that
/// cannot stop side threads says so in words the lead reads.
#[tokio::test]
async fn thread_stop_reaches_the_harness_over_mcp_and_the_socket() {
    let (h, _) = team_harness(4);
    let c = client(Arc::new(h.clone()), 0).await;
    let (ok, v) = call(&c, "thread", json!({"action": "stop"})).await;
    assert!(
        !ok && v.to_string().contains("thread stop needs thread_id"),
        "{v}"
    );
    // Changed contract (Nov 20): seqd's own harness stops side threads now; a thread that is not the caller's own is
    // refused as one it does not own, and nothing stops.
    let (ok, v) = call(&c, "thread", json!({"action": "stop", "thread_id": 7})).await;
    assert!(
        !ok && !v.to_string().contains("cannot stop side threads"),
        "{v}"
    );
    let (ok, v) = call(&c, "thread", json!({"action": "halt", "thread_id": 7})).await;
    // Changed contract: the refusal names `rename` and `settle` after `stop` now.
    assert!(!ok && v.to_string().contains("archive, stop"), "{v}");

    let dir = tempfile::Builder::new()
        .prefix("seqmcp-stop-")
        .tempdir()
        .unwrap();
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    let s = serve(dir.path().join("h.sock"), hd).await;
    let lead = Caller {
        run_id: "lead-a".into(),
        depth: 0,
    };
    let e = s.thread_stop(&lead, 7).await.unwrap_err();
    assert!(!e.to_string().contains("cannot stop side threads"), "{e}");
}

/// Nov 20: a Devin Pilot under `seqd brief` asked to stop a side thread and was told "this harness cannot stop side
/// threads". The lead stops its own working side thread: `await` reports it ended, at once, and another lead cannot stop it.
#[tokio::test]
async fn seqd_harness_stops_the_leads_own_working_side_thread() {
    let (h, _) = team_harness(4);
    let lead = client(Arc::new(h.clone()), 0).await;
    let (ok, v) = call(
        &lead,
        "delegate",
        json!({"agent": "codex", "prompt": "hold this"}),
    )
    .await;
    assert!(ok, "{v}");
    let task = v["task_id"].clone();
    let (_, r) = call(&lead, "await", json!({"task_id": task, "timeout_ms": 50})).await;
    assert_eq!(r["status"], "running", "{r}");
    let thread = r["thread_id"].as_i64().expect("the task names its thread");
    // Control: another lead's caller does not own it.
    let stranger = Caller {
        run_id: "someone-else".into(),
        depth: 0,
    };
    assert!(h.thread_stop(&stranger, thread).await.is_err());
    let (ok, v) = call(
        &lead,
        "thread",
        json!({"action": "stop", "thread_id": thread}),
    )
    .await;
    assert!(ok, "{v}");
    let started = std::time::Instant::now();
    let (_, r) = call(
        &lead,
        "await",
        json!({"task_id": task, "timeout_ms": 10_000}),
    )
    .await;
    // Changed contract (lane K2): a stop is neither done nor failed; the lead hears `stopped` and that it stopped it.
    assert_eq!(r["status"], "stopped", "{r}");
    assert!(
        r["result"]
            .as_str()
            .unwrap_or_default()
            .contains("You stopped it"),
        "{r}"
    );
    assert!(!r.to_string().contains("failed"), "{r}");
    let (ok, v) = call(&lead, "thread", json!({"action": "list"})).await;
    assert!(ok, "{v}");
    assert!(v.to_string().contains("\"status\":\"stopped\""), "{v}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

/// What a tool call said, as plain text.
fn said(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}

/// `await` on the task a `delegate` or `thread` message gave, for at most `ms`.
async fn await_task(
    c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
    v: &Value,
    ms: u64,
) -> Value {
    call(
        c,
        "await",
        json!({"task_id": v["task_id"], "timeout_ms": ms}),
    )
    .await
    .1
}

/// An agent its lead's workspace bars is never opened as a helper, whichever way the helper would start: a delegate with
/// a free slot (its new thread is taken back), a delegate that waits for a slot, and a message to a side thread the lead
/// already has. The barred agent is launched no time after the bar, and each time the lead is told why. Control: an
/// allowed helper starts.
#[tokio::test]
async fn a_helper_its_workspace_bars_is_never_opened() {
    // Every wait below is on a fake CLI's process: the whole test fails after two minutes rather than hang.
    tokio::time::timeout(
        std::time::Duration::from_secs(120),
        a_helper_its_workspace_bars_is_never_opened_within(),
    )
    .await
    .expect("the test ran past two minutes");
}

async fn a_helper_its_workspace_bars_is_never_opened_within() {
    use sequence_core::workspace_policy::WorkspacePolicy;
    let dir = std::env::temp_dir().join(format!("seq-mcp-barred-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("seq.db");
    let s = sequence_core::Store::open(&db).unwrap();
    let ws = s.create_workspace("Studio", "me").unwrap().id;
    let lead = s.create_thread("Lead", "codex", None).unwrap();
    s.set_thread_workspace(lead, &ws).unwrap();
    // One slot, so a second side thread waits for it, and room for several in all.
    sequence_core::team::set_child_cap(&s, lead, 5).unwrap();
    let seen: Arc<Mutex<Vec<String>>> = Arc::default();
    let (inner, log) = (fake_spawner(), seen.clone());
    let spawner: Spawner = Arc::new(move |sp: Spawn| {
        log.lock().unwrap().push(sp.agent.clone());
        inner(sp)
    });
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { Decision::Allow }.boxed());
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let store = sequence_core::Store::open(&db).unwrap();
    let h = LocalHarness::with_team_limit(store, approver, spawner, DEFAULT_MAX_DEPTH, tx, 1);
    h.bind_run("run-d0", lead);
    let c = client(Arc::new(h.clone()), 0).await;
    let launched = |agent: &str| seen.lock().unwrap().iter().filter(|a| *a == agent).count();

    // Before any bar: a Claude side thread runs and ends.
    let (ok, v) = call(
        &c,
        "delegate",
        json!({"agent": "claude", "prompt": "hello"}),
    )
    .await;
    assert!(ok, "{v}");
    let side = await_task(&c, &v, 30_000).await;
    assert_eq!(side["status"], "done", "{side}");
    let side = side["thread_id"].as_i64().unwrap();
    assert_eq!(launched("claude"), 1);

    // The workspace's admins now list Codex alone.
    let codex_only = WorkspacePolicy {
        allowed_agents: Some(vec!["codex".into()]),
    };
    s.set_workspace_policy(&ws, "me", &codex_only).unwrap();
    let why = sequence_core::refusal::Refusal::agent("claude").message();

    // A free slot: the delegate is refused with why, and its thread is taken back.
    let (ok, v) = call(
        &c,
        "delegate",
        json!({"agent": "claude", "prompt": "hello again"}),
    )
    .await;
    assert!(!ok && said(&v).contains(&why), "{v}");
    let (_, listed) = call(&c, "thread", json!({"action": "list"})).await;
    assert_eq!(listed.as_array().unwrap().len(), 1, "{listed}");

    // Control: Codex is on the list; it starts and holds the one slot ("hold" keeps its turn open).
    let (ok, holder) = call(
        &c,
        "delegate",
        json!({"agent": "codex", "prompt": "hold the slot"}),
    )
    .await;
    assert!(ok, "{holder}");
    assert_eq!(launched("codex"), 1, "the allowed helper started");
    // A full batch: the Claude delegate waits as queued, and when the slot frees it is refused with why.
    let (ok, queued) = call(
        &c,
        "delegate",
        json!({"agent": "claude", "prompt": "your turn"}),
    )
    .await;
    assert!(ok, "{queued}");
    let holder = await_task(&c, &holder, 50).await["thread_id"]
        .as_i64()
        .unwrap();
    let (ok, v) = call(&c, "thread", json!({"action": "stop", "thread_id": holder})).await;
    assert!(ok, "{v}");
    let r = await_task(&c, &queued, 30_000).await;
    assert!(
        r["status"] == "failed" && said(&r["result"]).contains(&why),
        "{r}"
    );

    // A message to the Claude side thread made before the bar: refused with why.
    let (ok, v) = call(
        &c,
        "thread",
        json!({"action": "message", "thread_id": side, "prompt": "again"}),
    )
    .await;
    assert!(ok, "{v}");
    let r = await_task(&c, &v, 30_000).await;
    assert!(
        r["status"] == "failed" && said(&r["result"]).contains(&why),
        "{r}"
    );

    assert_eq!(
        launched("claude"),
        1,
        "no Claude helper was opened after the bar"
    );
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
