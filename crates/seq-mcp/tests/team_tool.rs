//! The `team` tool: listed only where the host says the run is an agent's turn in a shared chat, refused by a host
//! that has no such chat, and carried whole across the socket `seqd mcp` uses.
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

/// A host with `caps`; one that has a shared chat (`seen` is set) records each `team` call and answers it.
struct Host(Caps, Option<Arc<Mutex<Vec<TeamArgs>>>>);

#[async_trait::async_trait]
impl Harness for Host {
    async fn caps(&self, _: &Caller) -> Caps {
        self.0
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
    async fn team(&self, caller: &Caller, a: &TeamArgs) -> Result<Value, HarnessError> {
        let Some(seen) = &self.1 else {
            return Err(HarnessError::Failed(TEAM_REFUSED.into()));
        };
        seen.lock().unwrap().push(a.clone());
        Ok(json!({ "ok": true, "run": caller.run_id }))
    }
}

type Client = rmcp::service::RunningService<rmcp::RoleClient, C>;

async fn client(h: Arc<dyn Harness>, depth: u32) -> Client {
    let (a, b) = tokio::io::duplex(1 << 16);
    let caller = Caller {
        run_id: "turn-1".into(),
        depth,
    };
    let server = HarnessServer::new(h, caller, DEFAULT_MAX_DEPTH);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

async fn call(c: &Client, args: Value) -> (bool, Value) {
    let r = c
        .call_tool(
            CallToolRequestParams::new("team").with_arguments(args.as_object().unwrap().clone()),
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

fn in_chat(team: bool) -> Caps {
    Caps {
        team,
        ..Caps::default()
    }
}

#[tokio::test]
async fn team_is_listed_only_for_an_agents_own_turn_in_a_shared_chat() {
    let lists = |caps: Caps, depth: u32| async move {
        let c = client(Arc::new(Host(caps, None)), depth).await;
        let tools = c.list_all_tools().await.unwrap();
        tools.iter().any(|t| &*t.name == "team")
    };
    assert!(lists(in_chat(true), 0).await);
    assert!(!lists(in_chat(false), 0).await);
    // A side thread the turn started is not the chat's agent, and a direct message lists only its own small set.
    assert!(!lists(in_chat(true), 1).await);
    let dm = Caps {
        dm: true,
        ..in_chat(true)
    };
    assert!(!lists(dm, 0).await);
}

#[tokio::test]
async fn shared_handoffs_point_to_the_roster_and_local_ones_to_the_inbox() {
    let c = client(Arc::new(Host(in_chat(true), None)), 0).await;
    let tools = c.list_all_tools().await.unwrap();
    let team = tools.iter().find(|t| t.name == "team").unwrap();
    let to = &team.input_schema["properties"]["to"]["description"];
    let hint = to.as_str().unwrap();
    for field in ["who", "agents[].id", "owner", "role"] {
        assert!(hint.contains(field), "missing {field} in {hint}");
    }
    let local = tools.iter().find(|t| t.name == "handoff").unwrap();
    let hint = local.description.as_deref().unwrap();
    assert!(
        hint.contains("local") && hint.contains("inbox thread_id"),
        "{hint}"
    );
}

/// What every turn in a shared chat pays for the tool on `tools/list`. Changed contract: `handoff` (its action and
/// its two arguments) took the entry from 686 B to 907 B, so the ceiling moved from 750 to 950.
#[tokio::test]
async fn the_team_tools_list_entry_stays_under_950_bytes() {
    let c = client(Arc::new(Host(in_chat(true), None)), 0).await;
    let tools = c.list_all_tools().await.unwrap();
    let t = tools.iter().find(|t| &*t.name == "team").unwrap();
    let n = serde_json::to_string(t).unwrap().len();
    assert!(n < 950, "team's tools/list entry is {n} B");
}

#[tokio::test]
async fn a_host_with_no_shared_chat_refuses_and_one_with_gets_the_call_whole_across_the_socket() {
    let add =
        json!({ "action": "add", "id": "t2", "title": "Write the tests", "blocked_by": ["t1"] });
    let none = client(Arc::new(Host(in_chat(true), None)), 0).await;
    assert_eq!(call(&none, add.clone()).await, (false, json!(TEAM_REFUSED)));

    let dir = tempfile::Builder::new()
        .prefix("seqmcp-team-")
        .tempdir()
        .unwrap();
    let path = dir.path().join("h.sock");
    let seen = Arc::new(Mutex::new(vec![]));
    let host: Arc<dyn Harness> = Arc::new(Host(in_chat(true), Some(seen.clone())));
    let p = path.clone();
    tokio::spawn(async move { serve_socket(&p, host).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while sequence_core::ipc::connect(&path).await.is_err() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the socket server never came up");
    let far = client(Arc::new(SocketHarness { path }), 0).await;
    assert_eq!(
        call(&far, add).await,
        (true, json!({ "ok": true, "run": "turn-1" }))
    );
    assert!(call(&far, json!({ "action": "board" })).await.0);
    let want =
        |action: &str, id: Option<&str>, title: Option<&str>, blocked_by: &[&str]| TeamArgs {
            action: action.into(),
            id: id.map(String::from),
            title: title.map(String::from),
            blocked_by: blocked_by.iter().map(|s| s.to_string()).collect(),
            ..TeamArgs::default()
        };
    assert_eq!(
        *seen.lock().unwrap(),
        [
            want("add", Some("t2"), Some("Write the tests"), &["t1"]),
            want("board", None, None, &[]),
        ]
    );
}
