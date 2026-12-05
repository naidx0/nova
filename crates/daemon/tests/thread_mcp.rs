//! Nova MCP slice 1: a fake Pilot CLI speaks MCP (newline-delimited JSON-RPC over stdio) to the real `seqd mcp thread`,
//! launched with the thread and Pilot in env the way a turn's CLI config launches it. It posts a message, reads it back,
//! opens a sub-thread that folds under its parent in the store, and is refused a third level in one line; each call
//! leaves its quiet activity row.
use sequence_core::Store;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct FakeCli {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: i64,
}

impl FakeCli {
    fn start(db: &Path, thread: i64, pilot: &str) -> FakeCli {
        Self::start_env(db, thread, pilot, &[])
    }

    /// Started the way the app starts it, with more env (slice 2: its socket, the run, full autonomy).
    fn start_env(db: &Path, thread: i64, pilot: &str, env: &[(&str, String)]) -> FakeCli {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
        cmd.args(["mcp", "thread"])
            .env("SEQUENCE_DB", db)
            .env("SEQUENCE_THREAD_ID", thread.to_string())
            .env("SEQUENCE_PILOT_ID", pilot)
            .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        sequence_core::process::hide_console(&mut cmd);
        let mut child = cmd.spawn().expect("seqd starts");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut cli = FakeCli {
            child,
            stdin,
            stdout,
            next: 1,
        };
        let init = cli.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fake-pilot", "version": "0"}}),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "sequence", "{init}");
        cli.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        cli
    }

    fn send(&mut self, v: Value) {
        writeln!(self.stdin, "{v}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert!(
                self.stdout.read_line(&mut line).unwrap() > 0,
                "seqd closed stdout"
            );
            let v: Value = serde_json::from_str(line.trim()).unwrap();
            if v["id"] == id {
                return v;
            }
        }
    }

    /// One tool call: (is_error, the text it answered).
    fn call(&mut self, tool: &str, args: Value) -> (bool, String) {
        let r = self.request("tools/call", json!({"name": tool, "arguments": args}));
        let res = &r["result"];
        (
            res["isError"].as_bool().unwrap_or(false),
            res["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }
}

impl Drop for FakeCli {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn fake_cli_posts_reads_and_opens_sub_threads_through_seqd_mcp() {
    let dir = std::env::temp_dir().join(format!("seqd-thread-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("sequence.db");
    let top = Store::open(&db)
        .unwrap()
        .create_thread("Launch", "claude", None)
        .unwrap();

    let mut cli = FakeCli::start(&db, top, "mate:ada");
    let tools = cli.request("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    // Slice 2 added agent_spawn, agent_wait and approval_ask to slice 1's three; slice 3 memory_query, tickets_create.
    // Contract change (agents' settings tools): settings_read and settings_change make eleven; goal_set (genui slice 7a)
    // makes twelve.
    assert_eq!(names.len(), 12, "{names:?}");

    let (e, posted) = cli.call(
        "thread_post",
        json!({"text": "Ada here: starting the launch checklist"}),
    );
    assert!(!e, "{posted}");
    let (e, read) = cli.call("thread_read", json!({}));
    assert!(!e, "{read}");
    let read: Value = serde_json::from_str(&read).unwrap();
    assert_eq!(
        read["messages"][0]["body"],
        "Ada here: starting the launch checklist"
    );
    assert_eq!(read["messages"][0]["author"], "mate:ada");
    let (e, child) = cli.call("thread_child", json!({"goal": "Check the pricing page"}));
    assert!(!e, "{child}");
    let one = serde_json::from_str::<Value>(&child).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    drop(cli);

    // Inside the sub-thread a Pilot may open one more level, and no further.
    let mut cli = FakeCli::start(&db, one, "mate:ada");
    let (e, two) = cli.call("thread_child", json!({"goal": "Compare plan names"}));
    assert!(!e, "{two}");
    let two = serde_json::from_str::<Value>(&two).unwrap()["thread_id"]
        .as_i64()
        .unwrap();
    drop(cli);
    let mut cli = FakeCli::start(&db, two, "mate:ada");
    let (e, refused) = cli.call("thread_child", json!({"goal": "Too deep"}));
    assert!(e);
    assert_eq!(
        refused,
        "Sub-threads nest at most 2 deep; this one would be depth 3."
    );
    drop(cli);

    let s = Store::open(&db).unwrap();
    assert_eq!(
        s.thread(one).unwrap().unwrap().parent_id,
        Some(top),
        "folds under its parent"
    );
    assert_eq!(s.thread(two).unwrap().unwrap().parent_id, Some(one));
    assert_eq!(
        s.handoffs(top).unwrap()[0].task,
        "opened Sub-thread: Check the pricing page"
    );
    let rows: Vec<(String, String)> = s.thread_activity(top).unwrap();
    assert_eq!(
        rows,
        [
            ("mate:ada".to_string(), "posted".to_string()),
            ("mate:ada".to_string(), "read the thread".to_string()),
            ("mate:ada".to_string(), "opened a sub-thread".to_string()),
        ]
    );
    assert!(
        s.thread_activity(two).unwrap().is_empty(),
        "the refused call left no row"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The app's side of the socket for slice 2: it hears what `seqd mcp thread` wrote, starts the agent `agent_spawn` asks
/// for (a sub-thread under the caller's thread, as the app's `Live::spawn_member` makes it) and answers `await` with the
/// sub-thread's answer.
struct App {
    db: std::path::PathBuf,
    told: sequence_core::sync::Mutex<Vec<(i64, i64, i64)>>,
}

const ANSWER: &str = "The pricing page is right.\n- https://example.com/pricing";

#[async_trait::async_trait]
impl seq_mcp::Harness for App {
    async fn approve(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        _: &Value,
    ) -> sequence_core::approval::Decision {
        sequence_core::approval::Decision::Deny
    }
    async fn delegate(
        &self,
        _: &seq_mcp::Caller,
        _: &seq_mcp::DelegateArgs,
    ) -> Result<String, seq_mcp::HarnessError> {
        Err(seq_mcp::HarnessError::Failed("not here".into()))
    }
    async fn memory_read(
        &self,
        _: &seq_mcp::Caller,
        _: &str,
        _: u32,
    ) -> Result<Vec<seq_mcp::MemoryEntry>, seq_mcp::HarnessError> {
        Ok(vec![])
    }
    async fn memory_write(
        &self,
        _: &seq_mcp::Caller,
        _: seq_mcp::MemoryEntry,
    ) -> Result<(), seq_mcp::HarnessError> {
        Ok(())
    }
    async fn await_task(
        &self,
        _: &seq_mcp::Caller,
        task_id: &str,
        _: u64,
    ) -> Result<seq_mcp::TaskResult, seq_mcp::HarnessError> {
        assert_eq!(task_id, "task-7");
        Ok(seq_mcp::TaskResult::new(
            task_id,
            seq_mcp::TaskStatus::Done,
            ANSWER,
        ))
    }
    async fn thread_changed(
        &self,
        caller: &seq_mcp::Caller,
        thread_id: i64,
        after: i64,
        upto: i64,
    ) -> Result<(), seq_mcp::HarnessError> {
        assert_eq!(caller.run_id, "run-1");
        self.told.lock().unwrap().push((thread_id, after, upto));
        Ok(())
    }
    async fn agent_spawn(
        &self,
        caller: &seq_mcp::Caller,
        thread_id: i64,
        task: &str,
        pilot: Option<&str>,
    ) -> Result<Value, seq_mcp::HarnessError> {
        assert_eq!((caller.run_id.as_str(), pilot), ("run-1", Some("bo")));
        let tid = Store::open(&self.db)
            .unwrap()
            .create_thread_as(task, "codex", Some(thread_id), "chat", None)
            .unwrap();
        Ok(
            json!({"handle": "task-7", "thread_id": tid, "pilot": "mate:bo", "name": "Bo", "agent": "codex"}),
        )
    }
}

fn answer_of(text: &str) -> Value {
    serde_json::from_str::<Value>(text).unwrap()["answer"].clone()
}

#[test]
fn through_the_apps_socket_writes_are_told_spawn_waits_and_asks_are_answered() {
    let dir = std::env::temp_dir().join(format!("seqd-thread-mcp2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("sequence.db");
    let top = Store::open(&db)
        .unwrap()
        .create_thread("Launch", "claude", None)
        .unwrap();
    let app = std::sync::Arc::new(App {
        db: db.clone(),
        told: Default::default(),
    });
    let socket = dir.join("approvals.sock");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (h, sp) = (app.clone(), socket.clone());
    rt.spawn(async move { seq_mcp::serve_socket(&sp, h).await });
    // wait: a real socket the separate seqd process connects to; serve_socket gives no ready signal.
    std::thread::sleep(std::time::Duration::from_millis(300));
    let env = [
        ("SEQUENCE_SOCKET", socket.to_string_lossy().into_owned()),
        ("SEQUENCE_RUN_ID", "run-1".to_string()),
    ];
    let mut cli = FakeCli::start_env(&db, top, "mate:ada", &env);

    // Live refresh: a post is told to the app with the rows it wrote (the post and its activity row).
    let (e, posted) = cli.call("thread_post", json!({"text": "On it"}));
    assert!(!e, "{posted}");
    let id = serde_json::from_str::<Value>(&posted).unwrap()["message_id"]
        .as_i64()
        .unwrap();
    let told = app.told.lock().unwrap().clone();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        (told[0].0, told[0].1 < id, told[0].2 > id),
        (top, true, true),
        "{told:?}"
    );

    // agent_spawn starts Bo in a sub-thread; the parent shows Bo joining; agent_wait returns the answer.
    let (e, spawned) = cli.call(
        "agent_spawn",
        json!({"task": "Check the pricing page", "pilot": "bo"}),
    );
    assert!(!e, "{spawned}");
    let spawned: Value = serde_json::from_str(&spawned).unwrap();
    assert_eq!(spawned["handle"], "task-7");
    let sub = spawned["thread_id"].as_i64().unwrap();
    let (e, waited) = cli.call("agent_wait", json!({"handle": "task-7", "timeout": 5}));
    assert!(!e, "{waited}");
    assert_eq!(answer_of(&waited), ANSWER);
    {
        let s = Store::open(&db).unwrap();
        let row = s
            .thread_lines_since(top, 0, 50)
            .unwrap()
            .into_iter()
            .find(|l| l.kind == "spawned")
            .expect("the member row");
        let v: Value = serde_json::from_str(&row.body).unwrap();
        assert_eq!(
            (v["name"].as_str(), v["thread"].as_i64(), v["task"].as_str()),
            (Some("Bo"), Some(sub), Some("Check the pricing page"))
        );
        assert_eq!(s.thread(sub).unwrap().unwrap().parent_id, Some(top));
    }

    // approval_ask posts the question card and returns the person's pick (a helper picks "Hold").
    let picker_db = db.clone();
    let picker = std::thread::spawn(move || {
        let s = Store::open(&picker_db).unwrap();
        for _ in 0..100 {
            let card = s
                .thread_lines_since(top, 0, 100)
                .unwrap()
                .into_iter()
                .rev()
                .find(|l| l.kind == "card");
            if let Some(card) = card {
                s.card_answer(top, card.id, "Hold", "me").unwrap();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("no card was posted");
    });
    let (e, asked) = cli.call(
        "approval_ask",
        json!({"question": "Ship the pricing page?", "options": ["Ship", "Hold"], "timeout": 10}),
    );
    picker.join().unwrap();
    assert!(!e, "{asked}");
    assert_eq!(answer_of(&asked), "Hold");

    // Slice 3: memory_query returns the seeded note of this chat (not another chat's); tickets_create posts the card.
    {
        let s = Store::open(&db).unwrap();
        let other = s.create_thread("Elsewhere", "claude", None).unwrap();
        // As the harness's `memory_write` keeps them: scope `agent` in a folder-less thread is that chat's note.
        s.mem_remember_scoped(
            top,
            "agent",
            "deploy",
            "Deploy from the release branch",
            None,
            "run-1",
        )
        .unwrap();
        s.mem_remember_scoped(
            other,
            "agent",
            "deploy-b",
            "Deploy on Fridays",
            None,
            "run-1",
        )
        .unwrap();
    }
    let (e, found) = cli.call("memory_query", json!({"query": "deploy"}));
    assert!(!e, "{found}");
    let found: Value = serde_json::from_str(&found).unwrap();
    let rows = found["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{found}");
    assert_eq!(
        (rows[0]["source"].as_str(), rows[0]["text"].as_str()),
        (Some("chat"), Some("Deploy from the release branch"))
    );
    let (e, made) = cli.call(
        "tickets_create",
        json!({"title": "Fix the pricing page", "body": "The Pro plan reads $0."}),
    );
    assert!(!e, "{made}");
    let ticket = serde_json::from_str::<Value>(&made).unwrap()["ticket_id"]
        .as_i64()
        .unwrap();
    {
        let s = Store::open(&db).unwrap();
        let card = s.thread_lines_since(top, ticket - 1, 1).unwrap().remove(0);
        assert_eq!((card.id, card.kind.as_str()), (ticket, "card"));
        let c: Value = serde_json::from_str(&card.body).unwrap();
        assert_eq!(
            (
                c["card"].as_str(),
                c["title"].as_str(),
                c["status"].as_str(),
                c["owner"].as_str()
            ),
            (
                Some("ticket"),
                Some("Fix the pricing page"),
                Some("open"),
                Some("mate:ada")
            )
        );
    }
    drop(cli);

    // Full autonomy: answered on its own, at once, and logged.
    let mut full = env.to_vec();
    full.push(("SEQUENCE_THREAD_ON_ITS_OWN", "1".to_string()));
    let mut cli = FakeCli::start_env(&db, top, "mate:ada", &full);
    let (e, asked) = cli.call(
        "approval_ask",
        json!({"question": "Merge it?", "timeout": 1}),
    );
    assert!(!e, "{asked}");
    assert_eq!(answer_of(&asked), "Approve");
    drop(cli);

    // A spawn from a depth-2 sub-thread is refused in one line, before the app is asked.
    let two = {
        let s = Store::open(&db).unwrap();
        let one = s
            .create_thread_as("one", "claude", Some(top), "handoff", None)
            .unwrap();
        s.create_thread_as("two", "claude", Some(one), "handoff", None)
            .unwrap()
    };
    let mut cli = FakeCli::start_env(&db, two, "mate:ada", &env);
    let (e, refused) = cli.call("agent_spawn", json!({"task": "Too deep"}));
    assert!(e);
    assert_eq!(
        refused,
        "Sub-threads nest at most 2 deep; this one would be depth 3."
    );
    drop(cli);
    let rows: Vec<String> = Store::open(&db)
        .unwrap()
        .thread_activity(top)
        .unwrap()
        .into_iter()
        .map(|r| r.1)
        .collect();
    assert_eq!(
        rows,
        [
            "posted",
            "started a subagent",
            "asked the person",
            "looked up memory",
            "opened a ticket",
            "asked the person"
        ]
    );
    drop(rt);
    let _ = std::fs::remove_dir_all(&dir);
}

/// One POST to `seqd mcp http` with these headers and newline JSON-RPC lines: (status code, the answer's lines).
fn post(port: u16, headers: &[(&str, String)], lines: &[Value]) -> (u16, Vec<Value>) {
    use std::io::Read;
    let body: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let head: String = headers
        .iter()
        .map(|(k, v)| format!("{k}: {v}\r\n"))
        .collect();
    write!(
        s,
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{head}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    let code = head.split(' ').nth(1).unwrap().parse().unwrap();
    let lines = body
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    (code, lines)
}

fn session(calls: &[(&str, Value)]) -> Vec<Value> {
    let mut lines = vec![
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "remote-pilot", "version": "0"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    for (i, (tool, args)) in calls.iter().enumerate() {
        lines.push(json!({"jsonrpc": "2.0", "id": i + 2, "method": "tools/call", "params": {"name": tool, "arguments": args}}));
    }
    lines
}

fn answer_text(lines: &[Value], id: i64) -> String {
    let l = lines.iter().find(|l| l["id"] == id).expect("an answer");
    assert_ne!(l["result"]["isError"], true, "{l}");
    l["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Slice 3: `seqd mcp http` serves the same tools over HTTP; each connection's thread and Pilot come from its headers,
/// two connections on two threads each read back only their own post, and a missing header or an unknown thread is
/// refused with one JSON error line.
#[test]
fn over_http_each_connection_is_scoped_by_its_headers() {
    let dir = std::env::temp_dir().join(format!("seqd-thread-mcp3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("sequence.db");
    let (a, b) = {
        let s = Store::open(&db).unwrap();
        (
            s.create_thread("Launch", "claude", None).unwrap(),
            s.create_thread("Film", "claude", None).unwrap(),
        )
    };
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    cmd.args(["mcp", "http", "--port", &port.to_string()])
        .env("SEQUENCE_DB", &db)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    sequence_core::process::hide_console(&mut cmd);
    let mut server = cmd.spawn().expect("seqd starts");
    let up = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
    });
    assert!(up, "seqd mcp http listens");

    let scoped = |t: i64, who: &str| {
        vec![
            ("X-Sequence-Thread", t.to_string()),
            ("X-Sequence-Pilot", who.to_string()),
        ]
    };
    for (t, who, text) in [(a, "mate:ada", "From Launch"), (b, "mate:bo", "From Film")] {
        let (code, lines) = post(
            port,
            &scoped(t, who),
            &session(&[
                ("thread_post", json!({"text": text})),
                ("thread_read", json!({})),
            ]),
        );
        assert_eq!(code, 200, "{lines:?}");
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "sequence");
        let read: Value = serde_json::from_str(&answer_text(&lines, 3)).unwrap();
        let bodies: Vec<&str> = read["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["body"].as_str().unwrap())
            .collect();
        assert_eq!(bodies, [text], "only its own thread's rows");
        assert_eq!(read["thread_id"], t);
    }
    let s = Store::open(&db).unwrap();
    for (t, who) in [(a, "mate:ada"), (b, "mate:bo")] {
        let rows = s.thread_activity(t).unwrap();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert!(rows.iter().all(|r| r.0 == who), "{rows:?}");
    }

    // Refused in one JSON line: no Pilot header; a thread that does not exist.
    let calls = session(&[("thread_read", json!({}))]);
    let (code, lines) = post(port, &[("X-Sequence-Thread", a.to_string())], &calls);
    assert_eq!((code, lines.len()), (400, 1), "{lines:?}");
    assert!(lines[0]["error"]
        .as_str()
        .unwrap()
        .contains("X-Sequence-Pilot"));
    let (code, lines) = post(port, &scoped(a + 1000, "mate:ada"), &calls);
    assert_eq!((code, lines.len()), (400, 1), "{lines:?}");
    assert_eq!(
        lines[0]["error"],
        format!("Thread {} does not exist.", a + 1000)
    );
    assert_eq!(
        s.thread_max_id(a + 1000).unwrap(),
        0,
        "the refused call wrote nothing"
    );
    let _ = server.kill();
    let _ = server.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seqd_mcp_thread_without_a_thread_refuses_in_one_line() {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    cmd.args(["mcp", "thread"])
        .env_remove("SEQUENCE_THREAD_ID")
        .env(
            "SEQUENCE_DB",
            std::env::temp_dir().join("seqd-thread-mcp-none.db"),
        )
        .stdin(Stdio::null());
    sequence_core::process::hide_console(&mut cmd);
    let out = cmd.output().unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty(), "stdout stays the MCP channel");
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.trim().lines().count(), 1, "{err}");
    assert!(err.contains("SEQUENCE_THREAD_ID"), "{err}");
}
