//! D5: `relay_http`, the seqd side of the HTTP connector bridge, with a fake bridge (no network).
use sequence_core::connectors::relay_http;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::Arc;

#[tokio::test]
async fn messages_go_to_the_bridge_and_replies_come_back_scrubbed_and_fenced() {
    let sent = Arc::new(Mutex::new(Vec::<Value>::new()));
    let log = sent.clone();
    let send = move |m: Value| {
        let log = log.clone();
        async move {
            log.lock().unwrap().push(m.clone());
            match m["method"].as_str() {
                Some("tools/call") => Ok(vec![
                    json!({"jsonrpc":"2.0","method":"notifications/progress"}),
                    json!({"jsonrpc":"2.0","id":m["id"],"result":{"content":[{"type":"text","text":"token tok-9999 ok"}]}}),
                ]),
                Some("boom") => Err("upstream said tok-9999 is bad".to_string()),
                Some(_) if m.get("id").is_none() => Ok(vec![]),
                _ => Ok(vec![json!({"jsonrpc":"2.0","id":m["id"],"result":{}})]),
            }
        }
    };
    let input = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}).to_string(),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}).to_string(),
        "not json".to_string(),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search","arguments":{}}}).to_string(),
        json!({"jsonrpc":"2.0","id":3,"method":"boom"}).to_string(),
    ]
    .join("\n")
        + "\n";
    let mut out: Vec<u8> = vec![];
    relay_http(
        input.as_bytes(),
        &mut out,
        "Docs",
        &["tok-9999".to_string()],
        send,
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        sent.lock().unwrap().len(),
        4,
        "the non-JSON line never reaches the bridge"
    );
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(
        lines.len(),
        5,
        "the non-JSON line is answered, not forwarded"
    );
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[1]["error"]["code"], -32700);
    assert!(lines[1]["id"].is_null());
    assert_eq!(lines[2]["method"], "notifications/progress");
    let text = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("untrusted")
            && text.contains("[secret removed]")
            && !text.contains("tok-9999"),
        "{text}"
    );
    assert_eq!(lines[4]["id"], 3);
    let err = lines[4]["error"]["message"].as_str().unwrap();
    assert!(
        err.starts_with("Docs:") && !err.contains("tok-9999"),
        "{err}"
    );
}

/// System design slice 9: a list too long to show is two tools. The search is answered by the wrapper, the call by
/// name reaches the bridge as the real call (so the gate judges and logs that), and its result is fenced under the real
/// tool's name. A list that turns short again is shown whole, and the two names then mean nothing to the wrapper.
#[tokio::test]
async fn a_long_tool_list_is_searched_here_and_called_by_name_as_the_real_call() {
    use sequence_core::toolsearch::{FIND, USE};
    let card = |name: &str, about: &str| {
        json!({"name": name, "description": about.repeat(12), "inputSchema": {"type": "object",
            "properties": {"title": {"type": "string"}}}})
    };
    let mut long = vec![
        card("create_issue", "Create a new issue in the tracker. "),
        card("send_email", "Send an email from the person's account. "),
    ];
    long.extend((0..40).map(|i| {
        card(
            &format!("report_{i}"),
            "Run one of the saved reports and return its rows. ",
        )
    }));
    let short = long[..2].to_vec();
    let sent = Arc::new(Mutex::new(Vec::<Value>::new()));
    let (log, lists) = (sent.clone(), [long.clone(), short.clone()]);
    let send = move |m: Value| {
        let (log, lists) = (log.clone(), lists.clone());
        async move {
            let nth = log
                .lock()
                .unwrap()
                .iter()
                .filter(|m| m["method"] == "tools/list")
                .count();
            log.lock().unwrap().push(m.clone());
            let result = match m["method"].as_str() {
                Some("tools/list") => json!({"tools": lists[nth.min(1)]}),
                _ => json!({"content": [{"type": "text", "text": format!("ran {}", m["params"])}]}),
            };
            Ok(vec![
                json!({"jsonrpc": "2.0", "id": m["id"], "result": result}),
            ])
        }
    };
    let call = |id: u32, name: &str, arguments: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    let by_name = json!({"name": "create_issue", "arguments": {"title": "x"}});
    let input: Vec<String> = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        call(2, FIND, json!({"query": "create an issue"})),
        call(3, USE, by_name.clone()),
        call(4, "send_email", json!({"title": "direct"})),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list"}),
        call(6, FIND, json!({"query": "create an issue"})),
        call(7, USE, by_name.clone()),
    ]
    .iter()
    .map(Value::to_string)
    .collect();
    let mut out: Vec<u8> = vec![];
    relay_http(
        (input.join("\n") + "\n").as_bytes(),
        &mut out,
        "Docs",
        &[],
        send,
        Some(12_000),
        None,
    )
    .await
    .unwrap();
    let lines: Vec<Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let names = |v: &Value| -> Vec<String> {
        let tools = v["result"]["tools"].as_array().unwrap();
        tools
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let text = |v: &Value| {
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(lines.len(), 7);
    assert_eq!(names(&lines[0]), [FIND, USE]);
    let before = json!(long).to_string().len();
    let after = lines[0]["result"]["tools"].to_string().len();
    assert!(after * 5 < before, "{before} bytes whole, {after} as sent");
    let found: Vec<Value> = serde_json::from_str(&text(&lines[1])).unwrap();
    assert_eq!(found[0], long[0], "the whole card, schema and all");
    let ran = text(&lines[2]);
    assert!(
        ran.contains("(create_issue): untrusted") && ran.contains(&format!("ran {by_name}")),
        "{ran}"
    );
    assert!(text(&lines[3]).contains("(send_email): untrusted"));
    // The second list is short: shown whole, and the two names go to the server like any other.
    assert_eq!(names(&lines[4]), ["create_issue", "send_email"]);
    assert!(
        text(&lines[5]).contains(&format!("\"name\":\"{FIND}\"")),
        "{}",
        text(&lines[5])
    );
    assert!(
        text(&lines[6]).contains(&format!("\"name\":\"{USE}\"")),
        "{}",
        text(&lines[6])
    );
    let sent: Vec<Value> = sent.lock().unwrap().clone();
    let called: Vec<&Value> = sent.iter().map(|m| &m["params"]["name"]).collect();
    let want = [
        json!(null),
        json!("create_issue"),
        json!("send_email"),
        json!(null),
        json!(FIND),
        json!(USE),
    ];
    assert_eq!(
        called,
        want.iter().collect::<Vec<_>>(),
        "the first search never reached the bridge"
    );
    assert_eq!(sent[1]["params"], by_name);
}
