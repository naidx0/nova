// #1205 (security re-check): the grant covers every method that reads or changes something, not only tools/call; an
// over-long line is refused (agent) or withheld (server) before it is parsed.
use super::*;
use serde_json::json;
use tokio::io::AsyncWriteExt;

fn msg(method: &str, id: Option<u64>) -> String {
    let mut v = json!({"jsonrpc": "2.0", "method": method, "params": {"uri": "file:///x"}});
    if let Some(id) = id {
        v["id"] = json!(id);
    }
    v.to_string()
}

/// Item 1: protocol and listing methods pass under any grant; reads of a resource, prompt or completion need Read; any
/// other method (unknown included) needs Write; a reply from the agent (no method) passes; a scoped method's params get
/// the same ambiguous-key check as a call's.
#[test]
fn every_method_but_protocol_and_listing_needs_a_scope() {
    let free = [
        "initialize",
        "ping",
        "notifications/initialized",
        "notifications/cancelled",
        "notifications/roots/list_changed",
        "tools/list",
        "resources/list",
        "resources/templates/list",
        "prompts/list",
        "logging/setLevel",
    ];
    for m in free {
        assert_eq!(client_line(&msg(m, Some(1))), ClientMsg::Forward, "{m}");
    }
    let read = [
        "resources/read",
        "resources/subscribe",
        "resources/unsubscribe",
        "prompts/get",
        "completion/complete",
    ];
    let write = [
        "resources/write",
        "sampling/createMessage",
        "Notifications/initialized",
        "tools/List",
        "",
    ];
    let want = read
        .iter()
        .map(|m| (m, Scope::Read))
        .chain(write.iter().map(|m| (m, Scope::Write)));
    for (m, scope) in want {
        let got = client_line(&msg(m, Some(4)));
        let expect = ClientMsg::Method {
            id: Some(json!(4)),
            method: m.to_string(),
            scope,
        };
        assert_eq!(got, expect, "{m}");
        let note = ClientMsg::Method {
            id: None,
            method: m.to_string(),
            scope,
        };
        assert_eq!(client_line(&msg(m, None)), note, "{m} as a notification");
    }
    let odd = r#"{"jsonrpc":"2.0","id":5,"method":7}"#;
    assert!(
        matches!(
            client_line(odd),
            ClientMsg::Method {
                scope: Scope::Write,
                ..
            }
        ),
        "a method that is not a string fails closed"
    );
    let reply = r#"{"jsonrpc":"2.0","id":9,"result":{"roots":[]}}"#;
    assert_eq!(
        client_line(reply),
        ClientMsg::Forward,
        "a reply to the server"
    );
    let near =
        r#"{"jsonrpc":"2.0","id":6,"method":"resources/read","params":{"URI":"a","NAME":"b"}}"#;
    let ClientMsg::Refuse(no) = client_line(near) else {
        panic!("ambiguous params on a scoped method were passed on")
    };
    assert!(no.contains("-32600"), "{no}");
}

fn row(grants: serde_json::Value) -> Connector {
    serde_json::from_value(
        json!({"id": "c-gmail", "name": "Gmail", "server": "", "kind": "stdio",
        "command": "cat", "args": [], "created_at": 0, "grants": grants}),
    )
    .unwrap()
}

/// Item 1: the refusal answers the request's id with -32000 and names the method, scope and connector; a grant with the
/// scope refuses nothing.
#[test]
fn a_method_out_of_the_grant_gets_a_32000_error() {
    let no = method_refusal(&row(json!([])), &json!(8), "resources/read", Scope::Read).unwrap();
    let v: Value = crate::json_from_str(&no).unwrap();
    assert_eq!(v["id"], 8);
    assert_eq!(v["error"]["code"], -32000);
    assert_eq!(
        v["error"]["message"],
        "resources/read needs the read scope of the Gmail connector, which is off. The person can turn it on in Tools."
    );
    let ro = row(json!(["read"]));
    assert_eq!(
        method_refusal(&ro, &json!(8), "prompts/get", Scope::Read),
        None
    );
    assert!(method_refusal(&ro, &json!(8), "x/y", Scope::Write).is_some());
}

/// Item 1 end to end through `relay_scoped` with no scopes: the server is `cat`, so what reaches it comes back. A
/// scoped request is answered with the refusal, a scoped notification is dropped unanswered, tools/list passes.
#[tokio::test]
async fn the_stdio_relay_refuses_a_scoped_method_and_drops_a_scoped_notification() {
    let child = spawn_server("cat", &[], &[]).unwrap();
    let (mut w, r) = tokio::io::duplex(1 << 16);
    let mut out: Vec<u8> = vec![];
    let c = row(json!([]));
    let input = [
        msg("resources/read", Some(7)),
        msg("resources/subscribe", None),
        msg("tools/list", Some(8)),
    ];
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
        |id: &Value, ask: Ask| {
            let no = match ask {
                Ask::Method(m, s) => method_refusal(&c, id, m, s),
                Ask::Tool(t) => refusal(&c, id, t),
            };
            async move { no }
        },
        |_t, _a| async { false },
    );
    let (got, ()) = tokio::join!(relay, writer);
    got.unwrap();
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| crate::json_from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0]["id"], 7);
    assert_eq!(lines[0]["error"]["code"], -32000, "{lines:?}");
    assert_eq!(lines[1]["id"], 8);
    assert_eq!(
        lines[1]["method"], "tools/list",
        "cat echoed tools/list: {lines:?}"
    );
}

/// A valid tools/call line of exactly `len` bytes.
fn padded_call(len: usize) -> String {
    let head = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_email","arguments":{"pad":""#;
    let tail = r#""}}}"#;
    format!("{head}{}{tail}", "a".repeat(len - head.len() - tail.len()))
}

/// Item 3: a line from the agent over 1 MiB (the ticket's 8 MB one, and one byte over) is refused with -32600 before it
/// is parsed or classified; a line of exactly 1 MiB is still read.
#[test]
fn an_agent_line_over_1_mib_is_refused_unparsed() {
    for len in [8 << 20, (1 << 20) + 1] {
        let l = padded_call(len);
        assert_eq!(l.len(), len);
        let ClientMsg::Refuse(no) = client_line(&l) else {
            panic!("a {len}-byte line was classified")
        };
        let v: Value = crate::json_from_str(&no).unwrap();
        assert_eq!(v["error"]["code"], -32600, "{no}");
        assert_eq!(
            v["error"]["message"],
            "Invalid Request: a message over 1 MiB"
        );
    }
    let at = padded_call(1 << 20);
    assert!(
        matches!(client_line(&at), ClientMsg::Call { .. }),
        "exactly 1 MiB"
    );
    // The cap counts bytes, not characters: 600,000 two-byte "é" are 1.2 MB but 600,000 characters.
    let head = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_email","arguments":{"pad":""#;
    let wide = format!("{head}{}{}", "é".repeat(600_000), r#""}}}"#);
    assert!(wide.chars().count() < 1 << 20 && wide.len() > 1 << 20);
    let ClientMsg::Refuse(no) = client_line(&wide) else {
        panic!(
            "a {}-byte line of multi-byte characters was classified",
            wide.len()
        )
    };
    let v: Value = crate::json_from_str(&no).unwrap();
    assert_eq!(v["error"]["code"], -32600, "{no}");
}

/// A valid reply to call 3 of exactly `len` bytes.
fn padded_reply(len: usize) -> String {
    let head = r#"{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":""#;
    let tail = r#""}]}}"#;
    format!("{head}{}{tail}", "b".repeat(len - head.len() - tail.len()))
}

/// Item 3: a server line over 16 MiB is withheld with the -32700 error and answers the pending call; one of exactly
/// 16 MiB still goes on.
#[test]
fn a_server_line_over_16_mib_is_withheld_and_answers_its_call() {
    let mut calls = BTreeMap::from([("3".to_string(), "read_email".to_string())]);
    let out = server_line(&padded_reply((16 << 20) + 1), "Gmail", &mut calls, &[]);
    assert!(out.len() < 1024, "the line went on: {} bytes", out.len());
    let v: Value = crate::json_from_str(&out).unwrap();
    assert_eq!(v["id"], 3, "{out}");
    assert_eq!(v["error"]["code"], -32700, "{out}");
    assert!(calls.is_empty(), "the call was answered");
    let mut calls = BTreeMap::from([("3".to_string(), "read_email".to_string())]);
    let out = server_line(&padded_reply(16 << 20), "Gmail", &mut calls, &[]);
    // C1c changed what "goes on" means: the line is still read and its result still answers the call, but the
    // untrusted body is capped at RESULT_BODY_MAX with its truncation marked (MAX_SERVER_LINE itself is
    // unchanged: one byte over it is still withheld, above).
    let v: Value = crate::json_from_str(&out).unwrap();
    assert_eq!(v["id"], 3, "exactly 16 MiB still goes on: {out}");
    assert!(
        out.len() < RESULT_BODY_MAX + 4096,
        "capped out: {} bytes",
        out.len()
    );
    let t = v["result"]["content"][0]["text"].as_str().unwrap();
    assert!(t.contains("[truncated ") && t.ends_with(END_FENCE), "{t}");
}

/// PR 1276 review: a reply over 16 MiB to a tools/call is withheld, and the call it answered no longer holds renewal
/// back: the next call still asks `renew` (the Google token is traded before it is sent). The server answers call 1
/// with a 17 MiB reply and any other call with a short one.
#[tokio::test]
async fn a_withheld_over_long_reply_does_not_stop_the_next_renewal() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    use tokio::io::AsyncBufReadExt;
    let script = "require('readline').createInterface({input: process.stdin}).on('line', l => {
        const m = JSON.parse(l);
        if (m.id === undefined) return;
        const text = 'a'.repeat(m.id === 1 ? 17 << 20 : 10);
        process.stdout.write(JSON.stringify({jsonrpc: '2.0', id: m.id, result: {content: [{type: 'text', text}]}}) + '\\n');
    });";
    let child = spawn_server("node", &["-e".into(), script.into()], &[]).unwrap();
    let (mut tx, rx) = tokio::io::duplex(1 << 16);
    let (out_w, out_r) = tokio::io::duplex(1 << 16);
    let renews = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = renews.clone();
    let relay = tokio::spawn(async move {
        relay_renewing(
            child,
            tokio::io::BufReader::new(rx),
            out_w,
            "Gmail",
            &[],
            &[],
            |_: &Value, _: Ask<'_>| async { None },
            |_, _| async { true },
            move |_: &[String]| {
                counted.fetch_add(1, SeqCst);
                async { Renew::Keep }
            },
            None,
            None::<NoElicit>,
        )
        .await
    });
    let mut lines = tokio::io::BufReader::new(out_r).lines();
    let call = |id: u64| {
        let m = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "read_email", "arguments": {}}});
        format!("{m}\n")
    };
    tx.write_all(call(1).as_bytes()).await.unwrap();
    let first: Value = crate::json_from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    tx.write_all(call(2).as_bytes()).await.unwrap();
    let second: Value = crate::json_from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    drop(tx);
    let _ = relay.await;
    assert_eq!(first["id"], 1, "{first}");
    assert_eq!(
        first["error"]["code"], -32700,
        "the 17 MiB reply was withheld: {first}"
    );
    assert_eq!(second["id"], 2, "{second}");
    assert_eq!(
        renews.load(SeqCst),
        2,
        "the withheld reply left call 1 pending, so call 2 was sent without renewing"
    );
}
