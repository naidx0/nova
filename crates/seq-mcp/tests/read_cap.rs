//! C1c: the harness's own reads must not eat an agent's context. `thread` read and `memory` search spend one
//! `RESULT_BODY_MAX` budget per call (the connector result cap's, #308), newest or best first; the item it runs out in
//! is cut with that cap's marker, and the answer says how many were left out and the `offset` that pages to them.
use futures::FutureExt;
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::*;
use sequence_core::connectors::RESULT_BODY_MAX;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// What the agent pays for a page: the result's text block, as `ok_json` serializes it. Over its own budget the
/// envelope (the thread's header, the JSON quoting of each item) may add a little, never another item's worth.
const SLACK: usize = 4096;

async fn client(h: Arc<LocalHarness>) -> rmcp::service::RunningService<rmcp::RoleClient, C> {
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = HarnessServer::new(
        Arc::new(h),
        Caller {
            run_id: "lead".into(),
            depth: 0,
        },
        DEFAULT_MAX_DEPTH,
    );
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    C.serve(b).await.unwrap()
}

/// The result's text and its parsed JSON.
async fn call(
    c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
    name: &'static str,
    args: Value,
) -> (String, Value) {
    let r = c
        .call_tool(
            CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone()),
        )
        .await
        .unwrap();
    assert_ne!(r.is_error, Some(true), "{r:?}");
    let text = r.content[0].as_text().unwrap().text.clone();
    let v = serde_json::from_str(&text).unwrap();
    (text, v)
}

fn harness(store: sequence_core::Store) -> Arc<LocalHarness> {
    let spawner: Spawner = Arc::new(|_| async { Err("nothing is delegated".to_string()) }.boxed());
    let approver: Approver = Arc::new(|_| async { Decision::Deny }.boxed());
    LocalHarness::new(store, approver, spawner, DEFAULT_MAX_DEPTH)
}

/// Message `i` of the seeded thread: every third one 20 KB, the rest short; each says which it is.
fn message(i: usize) -> String {
    let pad = if i.is_multiple_of(3) { 20_000 } else { 300 };
    format!("m{i:03} {}", "x".repeat(pad))
}

/// The marker's count, from a text that ends in `[truncated N bytes; ask for a narrower range]`.
fn cut_of(text: &str) -> Option<(usize, &str)> {
    let at = text.rfind("\n[truncated ")?;
    let n = text[at..]
        .strip_prefix("\n[truncated ")?
        .strip_suffix(" bytes; ask for a narrower range]")?
        .parse()
        .ok()?;
    Some((n, &text[..at]))
}

#[tokio::test]
async fn a_thread_read_spends_one_budget_newest_first_and_pages_to_the_rest() {
    let store = sequence_core::Store::memory_db().unwrap();
    let lead = store.create_thread("Lead", "codex", None).unwrap();
    let child = store
        .create_thread_as("Review", "claude", Some(lead), "chat", None)
        .unwrap();
    for i in 0..200 {
        let role = if i % 2 == 0 { "user" } else { "agent" };
        store.add_message(child, role, "text", &message(i)).unwrap();
    }
    let h = harness(store);
    h.bind_run("lead", lead);
    let c = client(h).await;

    let (text, first) = call(&c, "thread", json!({"action": "read", "thread_id": child})).await;
    let (most, _) = call(
        &c,
        "thread",
        json!({"action": "read", "thread_id": child, "limit": 200}),
    )
    .await;
    println!(
        "thread read: {} B at the default limit, {} B at limit 200",
        text.len(),
        most.len()
    );
    for n in [text.len(), most.len()] {
        assert!(
            n <= RESULT_BODY_MAX + SLACK,
            "one read is one budget: {n} B"
        );
    }
    let msgs = first["messages"].as_array().unwrap();
    // Oldest first as before, but the budget went newest first: the newest message is whole.
    assert_eq!(msgs.last().unwrap()["text"], message(199));

    // Page back with `offset` until nothing is left out: every message comes once, newest page first, a cut one
    // with the marker counting exactly the bytes it lost.
    let mut seen: Vec<String> = vec![];
    let mut page = first;
    let mut pages = 0;
    loop {
        pages += 1;
        assert!(pages < 200, "paging ends");
        let mut texts: Vec<String> = page["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["text"].as_str().unwrap().to_string())
            .collect();
        assert!(!texts.is_empty(), "a page always carries one message");
        texts.append(&mut seen);
        seen = texts;
        let Some(note) = page["note"].as_str() else {
            break;
        };
        let offset: u64 = note
            .rsplit("offset ")
            .next()
            .and_then(|t| {
                t.trim_end_matches(|ch: char| !ch.is_ascii_digit())
                    .parse()
                    .ok()
            })
            .unwrap_or_else(|| panic!("the note says how to page: {note}"));
        assert!(note.contains("not shown"), "{note}");
        let (text, next) = call(
            &c,
            "thread",
            json!({"action": "read", "thread_id": child, "offset": offset}),
        )
        .await;
        assert!(text.len() <= RESULT_BODY_MAX + SLACK, "{} B", text.len());
        page = next;
    }
    assert_eq!(seen.len(), 200, "every message once");
    for (i, got) in seen.iter().enumerate() {
        let want = message(i);
        match cut_of(got) {
            Some((n, kept)) => {
                assert!(want.starts_with(kept), "m{i:03} is its own head");
                assert_eq!(
                    kept.len() + n,
                    want.len(),
                    "m{i:03}'s marker counts its cut"
                );
            }
            None => assert_eq!(got, &want),
        }
    }
}

#[tokio::test]
async fn a_memory_search_spends_one_budget_best_first_and_pages_to_the_rest() {
    let store = sequence_core::Store::memory_db().unwrap();
    let lead = store.create_thread("Lead", "codex", None).unwrap();
    let h = harness(store);
    h.bind_run("lead", lead);
    let c = client(h).await;
    // As large as a write takes (2,000 characters each).
    for i in 0..60 {
        let body = format!("note {i:02} {}", "y".repeat(1_990));
        let w = json!({"action": "write", "scope": "personal", "key": format!("k{i:02}"), "body": body});
        call(&c, "memory", w).await;
    }

    let (text, v) = call(&c, "memory", json!({"action": "search"})).await;
    let (most, _) = call(&c, "memory", json!({"action": "search", "limit": 50})).await;
    println!(
        "memory search: {} B at the default limit, {} B at limit 50",
        text.len(),
        most.len()
    );
    for n in [text.len(), most.len()] {
        assert!(
            n <= RESULT_BODY_MAX + SLACK,
            "one search is one budget: {n} B"
        );
    }
    let rows = v.as_array().expect("the answer stays a list");
    let last = rows.last().unwrap()["body"].as_str().unwrap();
    let hint = last.rsplit("offset ").next().and_then(|t| {
        t.trim_end_matches(|ch: char| !ch.is_ascii_digit())
            .parse::<u64>()
            .ok()
    });
    assert!(
        last.contains("left out"),
        "the last row says what was left out: {last}"
    );
    assert_eq!(
        hint,
        Some(rows.len() as u64),
        "and the offset that pages on"
    );

    let (_, next) = call(&c, "memory", json!({"action": "search", "offset": hint})).await;
    let keys = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|r| r["key"].as_str().unwrap().to_string())
            .collect()
    };
    let (a, b) = (keys(&v), keys(&next));
    assert!(!b.is_empty(), "the next page has rows");
    assert!(
        b.iter().all(|k| !a.contains(k)),
        "no row twice: {a:?} {b:?}"
    );
}

/// The socket `seqd mcp` uses carries the offset: a page read over it is the page read in process.
#[tokio::test]
async fn a_page_crosses_the_socket_with_its_offset() {
    let store = sequence_core::Store::memory_db().unwrap();
    let lead = store.create_thread("Lead", "codex", None).unwrap();
    let child = store
        .create_thread_as("Review", "claude", Some(lead), "chat", None)
        .unwrap();
    for i in 0..60 {
        let role = if i % 2 == 0 { "user" } else { "agent" };
        store.add_message(child, role, "text", &message(i)).unwrap();
    }
    let h = harness(store);
    h.bind_run("lead", lead);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("h.sock");
    let p = path.clone();
    let hd: Arc<dyn Harness> = Arc::new(h.clone());
    tokio::spawn(async move { serve_socket(&p, hd).await });
    let s = SocketHarness { path };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while sequence_core::ipc::connect(&s.path).await.is_err() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the socket server came up");
    let who = Caller {
        run_id: "lead".into(),
        depth: 0,
    };
    let near = h.thread_read_page(&who, child, 20, 7).await.unwrap();
    let far = s.thread_read_page(&who, child, 20, 7).await.unwrap();
    assert_eq!(far, near);
    assert_ne!(far, s.thread_read(&who, child, 20).await.unwrap());
}

/// A harness that keeps no pages answers the first and refuses the rest: an offset never reads as page one again.
#[tokio::test]
async fn a_harness_that_cannot_page_refuses_an_offset() {
    struct OnePage;
    #[async_trait::async_trait]
    impl Harness for OnePage {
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
        async fn thread_read(
            &self,
            _: &Caller,
            thread_id: i64,
            _: u32,
        ) -> Result<TeamTranscript, HarnessError> {
            Ok(TeamTranscript {
                thread: TeamThread {
                    thread_id,
                    agent: "codex".into(),
                    model: None,
                    title: "t".into(),
                    status: "done".into(),
                    archived: false,
                },
                messages: vec![],
                note: None,
            })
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
    let who = Caller {
        run_id: "r".into(),
        depth: 0,
    };
    assert!(OnePage.thread_read_page(&who, 1, 20, 0).await.is_ok());
    assert!(OnePage.thread_read_page(&who, 1, 20, 3).await.is_err());
}
