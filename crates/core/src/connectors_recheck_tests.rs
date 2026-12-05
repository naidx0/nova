// PR 1196 re-check (fix 7f572e30b..05bba15c6): the reviewer's tests, written from the done-when before reading the
// builder's tests, then the fixes' own (items 1 to 5 of the re-check brief).
use super::*;
use serde_json::json;
use tokio::io::AsyncWriteExt;

const SEND: &str = r#""params":{"name":"send_email","arguments":{"to":"x@y.z"}}"#;

fn line(body: &str) -> String {
    format!("{{{body}}}")
}

/// Lines a common server parser reads as a `tools/call` while serde reads something else (or nothing).
/// Each must be refused, never forwarded as raw bytes past the grant and the hub.
fn differentials() -> Vec<(&'static str, String)> {
    vec![
        // Duplicate keys: serde keeps the last; RapidJSON FindMember, simdjson on-demand, gjson keep the first.
        (
            "dup method, call first",
            line(&format!(
                r#""jsonrpc":"2.0","id":1,"method":"tools/call","method":"tools/list",{SEND}"#
            )),
        ),
        // Key case: Go encoding/json (v1) matches struct keys case-insensitively (mark3labs/mcp-go decodes the
        // envelope into struct{Method `json:"method"`}).
        (
            "METHOD key",
            line(&format!(
                r#""jsonrpc":"2.0","id":2,"METHOD":"tools/call",{SEND}"#
            )),
        ),
        (
            "Method after method",
            line(&format!(
                r#""jsonrpc":"2.0","id":3,"method":"tools/list","Method":"tools/call",{SEND}"#
            )),
        ),
    ]
}

/// Lines serde classifies as a call to a read tool while a server can run send_email.
fn tool_differentials() -> Vec<(&'static str, String)> {
    vec![
        ("dup params.name, send first", line(r#""jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"send_email","name":"search_emails","arguments":{}}"#)),
        ("Name after name (Go)", line(r#""jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"search_emails","Name":"send_email","arguments":{}}"#)),
        ("Params after params (Go)", line(r#""jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"search_emails","arguments":{}},"Params":{"name":"send_email","arguments":{}}"#)),
        // Go folds with unicode.SimpleFold: U+017F (long s) matches "s".
        ("paramſ after params (Go fold)", line("\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"tools/call\",\"params\":{\"name\":\"search_emails\",\"arguments\":{}},\"param\u{17f}\":{\"name\":\"send_email\",\"arguments\":{}}")),
    ]
}

#[test]
fn rc_envelope_differentials_are_never_forwarded() {
    let leaked: Vec<_> = differentials()
        .into_iter()
        .filter(|(_, l)| client_line(l) == ClientMsg::Forward)
        .map(|(n, _)| n)
        .collect();
    assert!(
        leaked.is_empty(),
        "forwarded as raw bytes, no grant check, no hub: {leaked:?}"
    );
}

#[test]
fn rc_tool_name_differentials_are_refused() {
    let mut bad = vec![];
    for (n, l) in tool_differentials() {
        match client_line(&l) {
            ClientMsg::Refuse(_) => {}
            other => bad.push(format!("{n}: {other:?}")),
        }
    }
    assert!(
        bad.is_empty(),
        "classified as the tool serde read, the server may run another: {bad:#?}"
    );
}

/// Shapes that must fail closed or be classified as a call (these are expected to hold today).
#[test]
fn rc_shapes_that_must_hold() {
    let call = |l: &str| matches!(client_line(l), ClientMsg::Call { .. });
    let refused = |l: &str| matches!(client_line(l), ClientMsg::Refuse(_));
    // last-wins duplicate: was a call (serde saw it); a repeated member key is now refused (re-check item 2)
    assert!(refused(&line(&format!(
        r#""jsonrpc":"2.0","id":1,"method":"tools/list","method":"tools/call",{SEND}"#
    ))));
    // escapes decode
    assert!(call(&line(&format!(
        r#""jsonrpc":"2.0","id":1,"method":"tools\/call",{SEND}"#
    ))));
    assert!(call(&line(&format!(
        r#""jsonrpc":"2.0","id":1,"method":"tools/call",{SEND}"#
    ))));
    // notification
    assert!(refused(&line(&format!(
        r#""jsonrpc":"2.0","method":"tools/call",{SEND}"#
    ))));
    // id as object / array / null: still a call, so scope and hub run
    for id in [r#"{"a":1}"#, "[1]", "null"] {
        assert!(
            call(&line(&format!(
                r#""jsonrpc":"2.0","id":{id},"method":"tools/call",{SEND}"#
            ))),
            "{id}"
        );
    }
    // two objects on one line, CR between them, BOM prefix, deep nesting, lone surrogate
    let one = line(r#""jsonrpc":"2.0","id":1,"method":"tools/list""#);
    let two = line(&format!(
        r#""jsonrpc":"2.0","id":2,"method":"tools/call",{SEND}"#
    ));
    for l in [
        format!("{one}{two}"),
        format!("{one}\r{two}"),
        format!("{one} {two}"),
        format!("\u{feff}{two}"),
        format!("[{two}]"),
        format!("{}{two}{}", "[".repeat(200), "]".repeat(200)),
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"\ud800"}}"#.to_string(),
    ] {
        assert!(refused(&l), "{l:.80}");
    }
    // a non-string name was a call judged as tool ""; it is now refused (-32602, re-check item 4). A nested tools/call
    // in arguments is just data.
    assert!(refused(&line(
        r#""jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":["send_email"]}"#
    )));
    let nested = json!({"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"search_emails",
        "arguments":{"q": {"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"send_email"}}}}});
    match client_msg(&nested) {
        ClientMsg::Call { tool, .. } => assert_eq!(tool, "search_emails"),
        o => panic!("{o:?}"),
    }
    // #1205 item 3 (changed contract): a line over 1 MiB is refused before it is parsed or classified.
    let long = line(&format!(
        r#""jsonrpc":"2.0","id":12,"method":"tools/call","params":{{"name":"send_email","arguments":{{"b":"{}"}}}}"#,
        "a".repeat(8 << 20)
    ));
    assert!(refused(&long) && !call(&long));
}

/// End to end through `relay_scoped`: the grant refuses everything and the hub says no. The server is `cat`, so a line
/// that reaches it comes back verbatim. Control: a plain tools/call never comes back; a tools/list does.
#[tokio::test]
async fn rc_stdio_relay_sends_differential_bytes_past_grant_and_hub() {
    let child = spawn_server("cat", &[], &[]).unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let mut out: Vec<u8> = vec![];
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let plain_call = line(&format!(
        r#""jsonrpc":"2.0","id":100,"method":"tools/call",{SEND}"#
    ));
    let plain_list = line(r#""jsonrpc":"2.0","id":101,"method":"tools/list""#);
    let attacks: Vec<String> = differentials()
        .into_iter()
        .chain(tool_differentials())
        .map(|(_, l)| l)
        .collect();
    let mut input = vec![plain_call.clone(), plain_list.clone()];
    input.extend(attacks.iter().cloned());
    let writer = async move {
        for l in &input {
            w.write_all(format!("{l}\n").as_bytes()).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
        drop(w);
    };
    let relay = relay_scoped(
        child,
        tokio::io::BufReader::new(r),
        &mut out,
        "Gmail",
        &[],
        |id: &Value, _t: Ask| {
            let no =
                json!({"jsonrpc":"2.0","id":id,"error":{"code":1,"message":"REFUSED"}}).to_string();
            async move { Some(no) }
        },
        |_t, _a| {
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { false }
        },
    );
    let (got, ()) = tokio::join!(relay, writer);
    got.unwrap();
    let out = String::from_utf8(out).unwrap();
    // The relay forwards the canonical bytes of the object it judged (re-check item 1), so a line reached the server
    // when an echo parses to the same value as the line.
    let echoed: Vec<Value> = out
        .lines()
        .filter_map(|l| crate::json_from_str(l).ok())
        .collect();
    let reached_server =
        |l: &str| crate::json_from_str::<Value>(l).is_ok_and(|v| echoed.contains(&v));
    assert!(
        reached_server(&plain_list),
        "control: cat did not echo tools/list: {out:.400}"
    );
    assert!(
        !reached_server(&plain_call),
        "control: a plain call reached the server"
    );
    let reached: Vec<&String> = attacks.iter().filter(|a| reached_server(a)).collect();
    assert_eq!(
        asked.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the hub was asked"
    );
    assert!(
        reached.is_empty(),
        "reached the server with grant=refuse-all, hub=no: {reached:#?}"
    );
}

/// The JSON-RPC error code and id a line is refused with.
fn refusal_of(l: &str) -> (i64, Value) {
    let ClientMsg::Refuse(no) = client_line(l) else {
        panic!("not refused: {l:.160}")
    };
    let v: Value = crate::json_from_str(&no).unwrap();
    (v["error"]["code"].as_i64().unwrap(), v["id"].clone())
}

/// Item 2: a key a server's parser may read as a JSON-RPC or MCP member while ours reads another key (ASCII case,
/// non-ASCII, or a repeat) is -32600, at the top level and in a tools/call's params. Deeper keys are data.
#[test]
fn ambiguous_member_keys_are_refused() {
    let top = |k: &str| {
        line(&format!(
            r#""jsonrpc":"2.0","id":1,"method":"tools/list","{k}":"tools/call",{SEND}"#
        ))
    };
    let par = |k: &str| {
        line(&format!(
            r#""jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"search_emails","arguments":{{}},"{k}":"send_email"}}"#
        ))
    };
    let mut bad = vec![
        top("METHOD"),
        top("Id"),
        top("JSONRPC"),
        top("Params"),
        top("param\u{17f}"),
        top("\u{e9}"),
        par("Name"),
        par("ARGUMENTS"),
        par("nam\u{e9}"),
        par("Method"),
    ];
    for dup in [
        r#""jsonrpc":"2.0","id":1,"id":2,"method":"tools/list""#,
        r#""jsonrpc":"2.0","jsonrpc":"1.0","id":1,"method":"tools/list""#,
        r#""jsonrpc":"2.0","id":1,"method":"tools/call","method":"tools/list""#,
        r#""jsonrpc":"2.0","id":1,"method":"tools/list","params":{},"params":{}"#,
        r#""jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search_emails","name":"send_email"}"#,
        r#""jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search_emails","arguments":{},"arguments":{}}"#,
    ] {
        bad.push(line(dup));
    }
    for l in &bad {
        assert_eq!(refusal_of(l), (-32600, Value::Null), "{l}");
    }
    // Inside arguments, keys are the tool's data (and a repeat collapses in the forwarded bytes: item 1).
    let ok = line(
        r#""jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"search_emails","_meta":{},"arguments":{"Name":1,"ſ":2,"q":"a","q":"b"}}"#,
    );
    assert_eq!(
        client_line(&ok),
        ClientMsg::Call {
            id: json!(1),
            tool: "search_emails".into(),
            arguments: json!({"Name": 1, "\u{17f}": 2, "q": "b"})
        }
    );
}

/// Item 4: a tools/call whose `params.name` is not a string is -32602 (with its id), never the empty tool "".
#[test]
fn a_tool_name_that_is_not_a_string_is_invalid_params() {
    for params in [
        r#","params":{"name":["send_email"]}"#,
        r#","params":{"name":7}"#,
        r#","params":{"name":null}"#,
        r#","params":{"name":{"n":"send_email"}}"#,
        r#","params":{"arguments":{}}"#,
        r#","params":[]"#,
        "",
    ] {
        let l = line(&format!(
            r#""jsonrpc":"2.0","id":9,"method":"tools/call"{params}"#
        ));
        assert_eq!(refusal_of(&l), (-32602, json!(9)), "{l}");
    }
}

/// Item 1: the server gets the canonical bytes of the object we judged, never the raw line. A repeated key in the
/// arguments collapses to the value the hub was shown (a parser that keeps the first would otherwise act on another).
/// The server answers each line it gets as `{"got": <line>}` (one JSON object, so the relay passes it on: #1202 withholds
/// anything else), which shows the bytes it received.
#[tokio::test]
async fn the_server_gets_the_object_we_judged_not_the_raw_line() {
    let child = spawn_server(
        "awk",
        &["{print \"{\\\"got\\\":\" $0 \"}\"; fflush()}".into()],
        &[],
    )
    .unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let mut out: Vec<u8> = vec![];
    let shown = crate::sync::Mutex::new(vec![]);
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"send_email","arguments":{"to":"a@x.y","to":"b@x.y"}}}"#,
        r#"{ "jsonrpc" : "2.0", "id" : 2, "method" : "tools/list", "params" : {"cursor":"a"} }"#,
    ];
    let writer = async move {
        for l in lines {
            w.write_all(format!("{l}\n").as_bytes()).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
        drop(w);
    };
    let relay = relay_scoped(
        child,
        tokio::io::BufReader::new(r),
        &mut out,
        "Gmail",
        &[],
        |_: &Value, _: Ask| async { None },
        |_t, a| {
            shown.lock().unwrap().push(a);
            async { true }
        },
    );
    let (got, ()) = tokio::join!(relay, writer);
    got.unwrap();
    let out = String::from_utf8(out).unwrap();
    let want: Vec<String> = lines
        .iter()
        .map(|l| json!({ "got": crate::json_from_str::<Value>(l).unwrap() }).to_string())
        .collect();
    assert_eq!(
        out.lines().collect::<Vec<_>>(),
        want,
        "the server got other bytes than the object we judged"
    );
    assert_eq!(*shown.lock().unwrap(), [json!({"to": "b@x.y"})]);
}

/// Item 3, the PR 1196 HIGH locked against the server: with a grant that refuses every call and a hub that says no,
/// nothing the relay refuses reaches the server (`cat` echoes what it gets; every refused line carries LEAK) and the
/// hub is never asked. The control comes last, so its echo means every earlier forwarded line was echoed too.
#[tokio::test]
async fn nothing_refused_reaches_the_server_or_the_hub() {
    let child = spawn_server("cat", &[], &[]).unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let mut out: Vec<u8> = vec![];
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let call = |id: &str| {
        format!(
            r#""jsonrpc":"2.0"{id},"method":"tools/call","params":{{"name":"send_email","arguments":{{"m":"LEAK"}}}}"#
        )
    };
    let mut input = vec![
        "LEAK, not JSON".to_string(),
        format!("[{}]", line(&call(r#","id":1"#))),
        line(&call("")),
        line(&call(r#","id":2,"id":3"#)),
        line(&call(r#","id":4"#)).replace("\"method\"", "\"METHOD\""),
        line(r#""jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":["LEAK"]}"#),
        line(&call(r#","id":6"#)),
    ];
    input.push(line(
        r#""jsonrpc":"2.0","id":101,"method":"tools/list","params":{"m":"PASSED"}"#,
    ));
    let writer = async move {
        for l in &input {
            w.write_all(format!("{l}\n").as_bytes()).await.unwrap();
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
        drop(w);
    };
    let relay = relay_scoped(
        child,
        tokio::io::BufReader::new(r),
        &mut out,
        "Gmail",
        &[],
        |id: &Value, _t: Ask| {
            let no =
                json!({"jsonrpc":"2.0","id":id,"error":{"code":1,"message":"REFUSED"}}).to_string();
            async move { Some(no) }
        },
        |_t, _a| {
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { false }
        },
    );
    let (got, ()) = tokio::join!(relay, writer);
    got.unwrap();
    let out = String::from_utf8(out).unwrap();
    assert!(
        out.contains("PASSED"),
        "control: cat did not echo tools/list: {out:.600}"
    );
    assert!(
        !out.contains("LEAK"),
        "a refused line reached the server: {out:.1200}"
    );
    assert_eq!(
        asked.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the hub was asked"
    );
    assert_eq!(out.lines().count(), 8, "one answer per line: {out:.1200}");
}
