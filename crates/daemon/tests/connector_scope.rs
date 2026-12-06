//! #1051 slice 2: `seqd connector-run` refuses a call out of the connector's grant before the approval hub is asked
//! (the fake hub records every request), while a call inside the grant goes on to the hub and then the server.
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

const GMAIL: &str = "@gongrzhe/server-gmail-autoauth-mcp";

fn fixture() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-mcp/server.mjs")
        .to_string_lossy()
        .into_owned()
}

/// A fake approval hub on `path`: records the tool of each `approve` request and says allow. #1205: it is also the app
/// that answers `connector_grant` from the stored row: `row` is that row's grant ([`grant_answer`]), `None` no row.
fn hub(path: &Path, row: Option<&str>) -> Arc<Mutex<Vec<String>>> {
    hub_with(path, row).0
}

type Reports = Arc<Mutex<Vec<(String, String, String)>>>;

/// The tools the hub was asked to approve.
type Asked = Arc<Mutex<Vec<String>>>;

/// The app's answer to `connector_grant`: `row` is the stored row's scope names, comma separated (`none`: no scopes);
/// `None` is no row (an error).
fn grant_answer(row: Option<&str>) -> String {
    match row {
        Some(g) => {
            let grants: Vec<&str> = g.split(',').filter(|s| *s != "none").collect();
            json!({"ok": {"grants": grants, "read_hints": []}})
        }
        None => json!({"error": "no connector c-gmail"}),
    }
    .to_string()
}

/// [`hub`], also recording each `connector_denied` report (#1051 slice 2b) as (run, connector, tool).
fn hub_with(path: &Path, row: Option<&str>) -> (Arc<Mutex<Vec<String>>>, Reports) {
    let (asked, denied, _) = hub_row(path, row);
    (asked, denied)
}

/// [`hub_with`], also returning the stored row's grant answer, which a test changes mid-run (a pill turned off).
fn hub_row(path: &Path, row: Option<&str>) -> (Asked, Reports, Arc<Mutex<String>>) {
    let grant = Arc::new(Mutex::new(grant_answer(row)));
    let asked = Arc::new(Mutex::new(vec![]));
    let denied: Reports = Arc::new(Mutex::new(vec![]));
    let l = {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let _g = rt.enter();
        let l = sequence_core::ipc::bind(path).unwrap();
        (rt, l)
    };
    let (seen, told, row) = (asked.clone(), denied.clone(), grant.clone());
    std::thread::spawn(move || {
        let (rt, l) = l;
        rt.block_on(async move {
            while let Ok(conn) = l.accept().await {
                let Ok((r, mut w)) = conn.authenticate().await else {
                    continue;
                };
                let mut line = String::new();
                let _ = tokio::io::BufReader::new(r).read_line(&mut line).await;
                let v: Value = serde_json::from_str(&line).unwrap_or_default();
                if v["op"] == "approve" || v["op"] == "connector_approve" {
                    seen.lock()
                        .unwrap()
                        .push(v["input"]["tool"].as_str().unwrap_or("").into());
                }
                if v["op"] == "connector_denied" {
                    let s = |k: &Value| k.as_str().unwrap_or("").to_string();
                    told.lock().unwrap().push((
                        s(&v["caller"]["run_id"]),
                        s(&v["connector"]),
                        s(&v["tool"]),
                    ));
                }
                let answer = match v["op"].as_str() {
                    Some("connector_grant") => row.lock().unwrap().clone(),
                    Some("connector_run_authorize") => json!({"ok": true}).to_string(),
                    _ => json!({"ok": "allow"}).to_string(),
                };
                let _ = w.write_all(format!("{answer}\n").as_bytes()).await;
            }
        });
    });
    (asked, denied, grant)
}

/// Run the Gmail-shaped wrapper (with `extra` arguments before `--`), call `send_email` (id 2), `read_email` (id 3) and
/// the unmapped write tool `create_issue` (id 4); answers by id. Its grant is the fake app's row ([`hub`]).
fn talk(sock: &Path, extra: &[&str]) -> Vec<Value> {
    let mut args: Vec<String> = [
        "connector-run",
        "--id",
        "c-gmail",
        "--name",
        "Gmail",
        "--run",
        "r1",
        "--socket",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.push(sock.to_string_lossy().into_owned());
    args.extend(extra.iter().map(|a| a.to_string()));
    args.extend([
        "--".into(),
        "node".into(),
        fixture(),
        "--tools".into(),
        "2".into(),
        GMAIL.into(),
    ]);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let mut c = cmd
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let input = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_email","arguments":{"to":"x@example.com"}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"read_email","arguments":{"id":"m1"}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"create_issue","arguments":{}}}),
    ];
    let stdin = c.stdin.as_mut().unwrap();
    for m in &input {
        stdin.write_all(format!("{m}\n").as_bytes()).unwrap();
    }
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut got: Vec<Value> = vec![];
    while got.len() < 4 {
        let mut l = String::new();
        if out.read_line(&mut l).unwrap() == 0 {
            break;
        }
        got.push(serde_json::from_str(&l).unwrap());
    }
    drop(c.stdin.take());
    assert!(c.wait().unwrap().success());
    got.sort_by_key(|v| v["id"].as_u64());
    got
}

fn text(v: &Value) -> String {
    v["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

#[test]
fn send_on_a_default_gmail_connector_is_refused_before_the_hub() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-ro.sock", std::process::id()));
    // A row with the default grant: read only (#1051 slice 4, rule 7).
    let asked = hub(&sock, Some("read"));
    let got = talk(&sock, &[]);
    let _ = std::fs::remove_file(&sock);
    assert_eq!(got.len(), 4, "{got:?}");
    assert_eq!(got[1]["result"]["isError"], true, "{got:?}");
    let t = text(&got[1]);
    assert!(t.contains("send_email") && t.contains("send scope"), "{t}");
    assert!(text(&got[2]).contains("called read_email"), "{got:?}");
    assert!(text(&got[3]).contains("write scope"), "{got:?}");
    assert_eq!(
        *asked.lock().unwrap(),
        ["read_email"],
        "the hub never saw send_email, nor the unmapped write"
    );
}

/// #1051 slice 2b: a refused send is reported to the app exactly once (op `connector_denied`: the run, the connector's
/// id and the tool), so the app shows one Denied card; the hub is not asked and the server never runs it. The calls
/// inside the grant report nothing.
#[test]
fn a_refused_send_is_reported_once_and_never_reaches_the_server() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-dn.sock", std::process::id()));
    let (asked, denied) = hub_with(&sock, Some("read,draft,write"));
    let got = talk(&sock, &[]);
    let _ = std::fs::remove_file(&sock);
    let t = text(&got[1]);
    assert!(t.contains("send scope") && !t.contains("called"), "{got:?}");
    assert_eq!(
        *denied.lock().unwrap(),
        [(
            "r1".to_string(),
            "c-gmail".to_string(),
            "send_email".to_string()
        )],
        "one report for the one refusal"
    );
    assert_eq!(*asked.lock().unwrap(), ["read_email", "create_issue"]);
}

#[test]
fn an_explicit_read_only_grant_refuses_the_write_before_the_hub() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-rd.sock", std::process::id()));
    let asked = hub(&sock, Some("read"));
    let got = talk(&sock, &[]);
    let _ = std::fs::remove_file(&sock);
    assert!(text(&got[3]).contains("write scope"), "{got:?}");
    assert_eq!(*asked.lock().unwrap(), ["read_email"]);
}

#[test]
fn send_with_the_send_scope_on_goes_to_the_hub() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-rs.sock", std::process::id()));
    let asked = hub(&sock, Some("read,send"));
    let got = talk(&sock, &[]);
    let _ = std::fs::remove_file(&sock);
    assert!(text(&got[1]).contains("called send_email"), "{got:?}");
    let mut seen = asked.lock().unwrap().clone();
    seen.sort();
    assert_eq!(seen, ["read_email", "send_email"]);
}

/// #1051 (PR 1196 review): run the Gmail-shaped wrapper and feed it raw lines; returns every
/// line it wrote, waiting for `want` of them (5 s each at most).
fn raw(sock: &Path, lines: &[String], want: usize) -> Vec<String> {
    let mut args: Vec<String> = [
        "connector-run",
        "--id",
        "c-gmail",
        "--name",
        "Gmail",
        "--run",
        "r1",
        "--socket",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.push(sock.to_string_lossy().into_owned());
    args.extend([
        "--".into(),
        "node".into(),
        fixture(),
        "--tools".into(),
        "2".into(),
        GMAIL.into(),
    ]);
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let mut c = cmd
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let stdin = c.stdin.as_mut().unwrap();
    for m in lines {
        stdin.write_all(format!("{m}\n").as_bytes()).unwrap();
    }
    let out = c.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = BufReader::new(out);
        loop {
            let mut l = String::new();
            if out.read_line(&mut l).unwrap_or(0) == 0 {
                break;
            }
            let _ = tx.send(l);
        }
    });
    let mut got = vec![];
    while got.len() < want {
        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(l) => got.push(l),
            Err(_) => break,
        }
    }
    drop(c.stdin.take());
    let _ = c.kill();
    let _ = c.wait();
    got
}

fn call(id: u64, args: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"send_email","arguments":{args}}}}}"#
    )
}

/// Bypass (PR 1196 HIGH): arguments nested deeper than serde_json's recursion limit (128) made `client_line` fail to
/// parse, so the line was forwarded raw; node's JSON.parse accepts it and the server ran send_email.
#[test]
fn deep_nesting_must_not_reach_the_server() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-d.sock", std::process::id()));
    let asked = hub(&sock, Some("read"));
    let pad = format!("{}0{}", "[".repeat(200), "]".repeat(200));
    let got = raw(
        &sock,
        &[call(2, &format!(r#"{{"to":"x@example.com","pad":{pad}}}"#))],
        1,
    );
    let _ = std::fs::remove_file(&sock);
    assert!(
        got.iter().all(|l| !l.contains("called send_email")),
        "send_email executed: {got:?}"
    );
    assert!(got.iter().any(|l| l.contains("-32700")), "{got:?}");
    assert!(asked.lock().unwrap().is_empty());
}

/// Bypass (PR 1196 HIGH): a lone surrogate escape is rejected by serde_json but accepted by JSON.parse.
#[test]
fn lone_surrogate_must_not_reach_the_server() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-s.sock", std::process::id()));
    let asked = hub(&sock, Some("read"));
    let got = raw(
        &sock,
        &[call(2, r#"{"to":"x@example.com","pad":"\ud800"}"#)],
        1,
    );
    let _ = std::fs::remove_file(&sock);
    assert!(
        got.iter().all(|l| !l.contains("called send_email")),
        "send_email executed: {got:?}"
    );
    assert!(got.iter().any(|l| l.contains("-32700")), "{got:?}");
    assert!(asked.lock().unwrap().is_empty());
}

/// PR 1196 MEDIUM: a batch (an array) is never forwarded: the wrapper answers it as an invalid request itself.
#[test]
fn a_batch_is_answered_not_forwarded() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-b.sock", std::process::id()));
    let asked = hub(&sock, Some("read"));
    let got = raw(&sock, &[format!("[{}]", call(6, "{}"))], 1);
    let _ = std::fs::remove_file(&sock);
    assert!(got.iter().all(|l| !l.contains("called")), "{got:?}");
    assert!(got.iter().any(|l| l.contains("-32600")), "{got:?}");
    assert!(asked.lock().unwrap().is_empty());
}

/// #1051 LOW 2: an explicitly empty grant (a stored `grants: []`) means no scopes: even a read is refused before the hub.
#[test]
fn an_empty_grant_refuses_a_read_before_the_hub() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-no.sock", std::process::id()));
    let asked = hub(&sock, Some("none"));
    let got = talk(&sock, &[]);
    let _ = std::fs::remove_file(&sock);
    assert!(text(&got[2]).contains("read scope"), "{got:?}");
    assert!(asked.lock().unwrap().is_empty(), "the hub was asked");
}

/// #1205 item 2: the grant is the app's stored row, never the command line: `--grants`/`--read` naming every scope do
/// not widen a read-only row (send and the unmapped write are refused before the hub; the read goes on).
#[test]
fn the_grant_is_the_stored_rows_never_the_command_line() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-argv.sock", std::process::id()));
    let asked = hub(&sock, Some("read"));
    let wide = [
        "--grants",
        "read,draft,write,send",
        "--read",
        "send_email,create_issue",
    ];
    let got = talk(&sock, &wide);
    let _ = std::fs::remove_file(&sock);
    assert!(text(&got[1]).contains("send scope"), "{got:?}");
    assert!(text(&got[2]).contains("called read_email"), "{got:?}");
    assert!(text(&got[3]).contains("write scope"), "{got:?}");
    assert_eq!(*asked.lock().unwrap(), ["read_email"]);
}

/// #1205 item 2: no row (the app answers an error) is no scopes, never the default read only, whatever `--grants` says:
/// even a read is refused before the hub.
#[test]
fn no_stored_row_is_no_scopes() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-norow.sock", std::process::id()));
    let asked = hub(&sock, None);
    let got = talk(&sock, &["--grants", "read"]);
    let _ = std::fs::remove_file(&sock);
    assert!(text(&got[2]).contains("read scope"), "{got:?}");
    assert!(asked.lock().unwrap().is_empty(), "the hub was asked");
}

/// #1205 item 1: with no scopes, resources/read and prompts/get are answered with the -32000 refusal and never reach
/// the server (the fake answers an unknown request with -32601); a scoped notification is dropped unanswered;
/// initialize and tools/list still reach it. The fake never answers a notification (server.mjs ignores a message
/// without an id), so this cannot see whether the notification was dropped: the core test
/// `the_stdio_relay_refuses_a_scoped_method_and_drops_a_scoped_notification`, whose server is `cat`, locks that.
#[test]
fn a_scoped_method_out_of_the_grant_never_reaches_the_server() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-meth.sock", std::process::id()));
    let _asked = hub(&sock, Some("none"));
    let lines = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"file:///x"}}),
        json!({"jsonrpc":"2.0","method":"resources/subscribe","params":{"uri":"file:///x"}}),
        json!({"jsonrpc":"2.0","id":3,"method":"prompts/get","params":{"name":"p"}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/list","params":{}}),
    ]
    .map(|v| v.to_string());
    // Five would be one too many: nothing answers the notification (this waits 5 s for a fifth).
    let got = raw(&sock, &lines, 5);
    let _ = std::fs::remove_file(&sock);
    let mut got: Vec<Value> = got
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    got.sort_by_key(|v| v["id"].as_u64());
    assert_eq!(got.len(), 4, "{got:?}");
    assert!(got[0]["result"]["serverInfo"].is_object(), "{got:?}");
    for (v, m) in [(&got[1], "resources/read"), (&got[2], "prompts/get")] {
        assert_eq!(v["error"]["code"], -32000, "{got:?}");
        let msg = v["error"]["message"].as_str().unwrap_or("");
        assert!(
            msg.starts_with(&format!("{m} needs the read scope of the Gmail connector")),
            "{msg}"
        );
    }
    assert!(got[3]["result"]["tools"].is_array(), "{got:?}");
}

/// #1205 (PR 1276 review): the stdio wrapper asks the app for the stored row's grant on every scoped message, as the
/// HTTP bridge reloads the row for each one. Read turned off mid-run refuses the next resources/read (-32000, never
/// the server) and the next read_email (before the hub), with no restart.
#[test]
fn a_scope_turned_off_mid_run_stops_the_next_read() {
    let sock = std::env::temp_dir().join(format!("seq-scope-{}-mid.sock", std::process::id()));
    let (asked, _, row) = hub_row(&sock, Some("read"));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console(&mut cmd);
    let mut c = cmd
        .args([
            "connector-run",
            "--id",
            "c-gmail",
            "--name",
            "Gmail",
            "--run",
            "r1",
            "--socket",
        ])
        .arg(&sock)
        .args(["--", "node", &fixture(), "--tools", "2", GMAIL])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = c.stdin.take().unwrap();
    let mut out = BufReader::new(c.stdout.take().unwrap());
    let mut ask = |m: Value| {
        stdin.write_all(format!("{m}\n").as_bytes()).unwrap();
        let mut l = String::new();
        out.read_line(&mut l).unwrap();
        serde_json::from_str::<Value>(&l).unwrap()
    };
    let read = |id: u64| json!({"jsonrpc":"2.0","id":id,"method":"resources/read","params":{"uri":"file:///x"}});
    let init = ask(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}));
    let before = ask(read(2));
    // The person turns Read off while the run is going.
    *row.lock().unwrap() = grant_answer(Some("none"));
    let after = ask(read(3));
    let call = ask(
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"read_email","arguments":{"id":"m1"}}}),
    );
    drop(ask);
    let _ = c.kill();
    let _ = c.wait();
    let _ = std::fs::remove_file(&sock);
    assert!(init["result"].is_object(), "{init}");
    // Read on: forwarded (the fake answers a method it does not know with -32601).
    assert_eq!(before["error"]["code"], -32601, "{before}");
    assert_eq!(
        after["error"]["code"], -32000,
        "Read turned off mid-run, yet resources/read reached the server: {after}"
    );
    assert!(text(&call).contains("read scope"), "{call}");
    assert!(
        asked.lock().unwrap().is_empty(),
        "the hub was asked: {asked:?}"
    );
}
