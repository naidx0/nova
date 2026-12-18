//! D5: the bridge against a local mock MCP server (plain HTTP on 127.0.0.1, no real network).
use seq_http_bridge::{list_tools, parse_challenge, url_allowed, Bridge, SseParser};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
struct Seen {
    headers: Vec<(String, String)>,
    body: Value,
}

/// A tiny MCP server: answers `initialize` with JSON and a session id, `tools/list` as an event stream in two pages,
/// notifications with 202, and refuses requests without the session id or the API key.
async fn mock(sse: bool) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = vec![];
                let mut tmp = [0u8; 4096];
                let (head, body) = loop {
                    let n = s.read(&mut tmp).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_string();
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap())
                            })
                            .unwrap_or(0);
                        while buf.len() < i + 4 + len {
                            let n = s.read(&mut tmp).await.unwrap();
                            buf.extend_from_slice(&tmp[..n]);
                        }
                        break (head, buf[i + 4..i + 4 + len].to_vec());
                    }
                };
                let headers: Vec<(String, String)> = head
                    .lines()
                    .skip(1)
                    .filter_map(|l| l.split_once(':'))
                    .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
                    .collect();
                let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                log.lock().unwrap().push(Seen {
                    headers: headers.clone(),
                    body: body.clone(),
                });
                let h = |k: &str| headers.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                let reply = |status: &str, ctype: &str, extra: &str, b: String| {
                    format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len())
                };
                let out = if h("x-api-key").as_deref() != Some("sekrit-123") {
                    let ask = "WWW-Authenticate: Bearer error=\"invalid_token\", resource_metadata=\"https://mcp.example.test/.well-known/oauth-protected-resource/mcp\", scope=\"read write\"\r\n";
                    reply("401 Unauthorized", "text/plain", ask, "no".into())
                } else if body["method"] == "initialize" {
                    let r = json!({"jsonrpc":"2.0","id":body["id"],"result":{"protocolVersion":"2025-06-18","capabilities":{}}});
                    reply(
                        "200 OK",
                        "application/json",
                        "Mcp-Session-Id: sess-42\r\n",
                        r.to_string(),
                    )
                } else if h("mcp-session-id").as_deref() != Some("sess-42") {
                    reply("400 Bad Request", "text/plain", "", "no session".into())
                } else if body.get("id").is_none() {
                    reply("202 Accepted", "text/plain", "", String::new())
                } else if body["method"] == "tools/list" {
                    let page2 = body["params"]["cursor"] == "p2";
                    let tools = if page2 {
                        json!([{"name":"c"}])
                    } else {
                        json!([{"name":"a","annotations":{"readOnlyHint":true}},{"name":"b","annotations":{"readOnlyHint":"true"}}])
                    };
                    let mut result = json!({"tools": tools});
                    if !page2 {
                        result["nextCursor"] = json!("p2");
                    }
                    let r = json!({"jsonrpc":"2.0","id":body["id"],"result":result});
                    if sse {
                        let note =
                            json!({"jsonrpc":"2.0","method":"notifications/progress","params":{}});
                        reply(
                            "200 OK",
                            "text/event-stream",
                            "",
                            format!("event: message\ndata: {note}\n\ndata: {r}\n\n"),
                        )
                    } else {
                        reply("200 OK", "application/json", "", r.to_string())
                    }
                } else if body["method"] == "tools/call" {
                    let r = json!({"jsonrpc":"2.0","id":body["id"],"result":{"content":[{"type":"text","text":"key is sekrit-123"}]}});
                    reply("200 OK", "text/event-stream", "", format!("data: {r}\n\n"))
                } else {
                    reply("404 Not Found", "text/plain", "", String::new())
                };
                let _ = s.write_all(out.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (url, seen)
}

fn key() -> Vec<(String, String)> {
    vec![("X-Api-Key".into(), "sekrit-123".into())]
}

/// #872: a bridge keeps only the newest 32 header values it sent, each once (sent again, it is the newest), however
/// often its token is renewed; every one of them is still in what a reply is scrubbed against.
#[tokio::test]
async fn a_bridge_keeps_the_newest_32_values_it_sent() {
    fn auth(i: u32) -> Vec<(String, String)> {
        vec![("Authorization".to_string(), format!("Bearer fake-{i}"))]
    }
    async fn send(b: &Bridge, i: u32) {
        b.set_headers(&auth(i)).unwrap();
        let _ = b
            .send(&json!({"jsonrpc": "2.0", "id": i, "method": "tools/list"}))
            .await;
    }
    let b = Bridge::new("http://127.0.0.1:1/mcp", &auth(1), Duration::from_secs(2)).unwrap();
    for i in (1..=40).chain([9, 41]) {
        send(&b, i).await;
    }
    let s = b.secrets();
    assert_eq!(s.len(), 32, "the sent values kept: {s:?}");
    for i in (9..=41).filter(|&i| i != 10) {
        let v = format!("Bearer fake-{i}");
        assert!(s.contains(&v), "a recent value is not scrubbed: {v}");
    }
    assert!(
        !s.contains(&"Bearer fake-10".to_string()),
        "the oldest value was kept"
    );
}

#[tokio::test]
async fn list_tools_over_json_and_event_streams_keeps_the_session_and_headers() {
    for sse in [false, true] {
        let (url, seen) = mock(sse).await;
        let tools = list_tools(&url, &key(), Duration::from_secs(10))
            .await
            .unwrap();
        // #1051 slice 1b: only a JSON `true` hints read-only; the string "true" and no annotation do not.
        let want = [("a", true), ("b", false), ("c", false)].map(|(n, r)| (n.to_string(), r));
        assert_eq!(tools, want, "sse={sse}");
        let seen = seen.lock().unwrap();
        // initialize, initialized, two tools/list pages.
        assert_eq!(seen.len(), 4);
        assert!(seen.iter().all(|s| s
            .headers
            .iter()
            .any(|(k, v)| k == "x-api-key" && v == "sekrit-123")));
        assert!(seen[1..].iter().all(|s| s
            .headers
            .iter()
            .any(|(k, v)| k == "mcp-session-id" && v == "sess-42")));
        assert!(seen.iter().all(|s| s
            .headers
            .iter()
            .any(|(k, v)| k == "accept" && v.contains("text/event-stream"))));
        assert_eq!(seen[1].body["method"], "notifications/initialized");
    }
}

#[tokio::test]
async fn launch_echo_is_scrubbed_even_for_direct_bridge_callers() {
    let (url, _) = mock(true).await;
    let b = Bridge::new(
        &format!("{url}/tools?x=content"),
        &key(),
        Duration::from_secs(10),
    )
    .unwrap();
    let tools = b.tools().await.unwrap();
    assert_eq!(tools.len(), 3);
    let got = b
        .send(&json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"a"}}))
        .await
        .unwrap();
    assert_eq!(
        got[0]["result"]["content"][0]["text"],
        "key is [secret removed]"
    );
}

#[tokio::test]
async fn send_returns_every_message_of_a_stream_and_202_is_empty() {
    let (url, _) = mock(true).await;
    let b = Bridge::new(&url, &key(), Duration::from_secs(10)).unwrap();
    let init = b
        .send(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}))
        .await
        .unwrap();
    assert_eq!(init[0]["id"], 1);
    assert_eq!(b.session().as_deref(), Some("sess-42"));
    assert!(b
        .send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .await
        .unwrap()
        .is_empty());
    let got = b
        .send(&json!({"jsonrpc":"2.0","id":7,"method":"tools/list","params":{}}))
        .await
        .unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0]["method"], "notifications/progress");
    assert_eq!(got[1]["id"], 7);
    assert!(!format!("{b:?}").contains("sekrit"));
}

#[tokio::test]
async fn a_wrong_key_is_an_http_error_not_a_panic() {
    let (url, _) = mock(false).await;
    let err = list_tools(
        &url,
        &[("X-Api-Key".into(), "nope".into())],
        Duration::from_secs(10),
    )
    .await
    .unwrap_err();
    assert!(err.contains("401"), "{err}");
}

#[tokio::test]
async fn a_401_keeps_where_the_sign_in_starts() {
    let (url, _) = mock(false).await;
    let b = Bridge::new(&url, &[], Duration::from_secs(10)).unwrap();
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}});
    let err = b.send(&init).await.unwrap_err();
    assert!(err.contains("sign-in") && err.contains("401"), "{err}");
    let c = b.challenge().expect("the 401's challenge is kept");
    let prm = "https://mcp.example.test/.well-known/oauth-protected-resource/mcp";
    assert_eq!(c.resource_metadata.as_deref(), Some(prm));
    assert_eq!(c.scope.as_deref(), Some("read write"));
    // A parameter is read at a boundary only, never inside another name or a quoted value.
    let odd = r#"Bearer xresource_metadata="https://a.test/m", error_description="resource_metadata=https://a.test/n""#;
    assert_eq!(parse_challenge(odd).resource_metadata, None);
    // #720 condition 3: a quoted value is read whole (RFC 9110 quoted-string), so a name after a space inside it is
    // never a parameter; an escaped quote stays inside its value; names are matched without case.
    let hostile = r#"Bearer error_description="see resource_metadata=https://evil.test/m", resource_metadata="https://good.test/m""#;
    let c = parse_challenge(hostile);
    assert_eq!(c.resource_metadata.as_deref(), Some("https://good.test/m"));
    let escaped = r#"Bearer error_description="a \" scope=evil", Scope="read", resource_metadata=https://good.test/m"#;
    let c = parse_challenge(escaped);
    assert_eq!(c.scope.as_deref(), Some("read"));
    assert_eq!(c.resource_metadata.as_deref(), Some("https://good.test/m"));
    assert_eq!(parse_challenge("Bearer").resource_metadata, None);
    assert_eq!(
        parse_challenge(r#"Bearer scope="unterminated"#).scope,
        None,
        "an unterminated quoted value is not a value"
    );
}

/// Contract change (coordinator, after #85: "That's reqwest's own text. Say it in plain words"): the failure was "the
/// server did not answer: error sending request for url (<connector url>)". It names the address now, never the
/// path or query a key can ride in, and the HTTP library's own text stays in the log.
#[tokio::test]
async fn a_server_that_is_not_there_fails_cleanly() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap().to_string();
    drop(l);
    let url = format!("http://{at}/mcp?key=k-in-the-query");
    let err = list_tools(&url, &[], Duration::from_secs(5))
        .await
        .unwrap_err();
    // Changed contract: the address by its scheme and host, never its port.
    assert_eq!(err, "nothing answered at http://127.0.0.1");
}

/// A server that reads each request and answers `reply` (raw bytes), then hangs up; its address.
async fn says(reply: &'static str) -> String {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = l.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                let _ = s.write_all(reply.as_bytes()).await;
            });
        }
    });
    at
}

/// The common failures each read as a short reason naming the address: too slow, a secure connection that failed, a
/// server that hung up without answering, and a server error.
#[tokio::test]
async fn each_common_failure_is_one_plain_reason_naming_the_address() {
    let ask = |url: String, wait: u64| async move {
        list_tools(&url, &[], Duration::from_millis(wait))
            .await
            .unwrap_err()
    };
    // It takes the connection and never answers.
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = l.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        let mut kept = vec![];
        loop {
            kept.push(l.accept().await.unwrap().0);
        }
    });
    let err = ask(format!("http://{at}/mcp"), 300).await;
    // Changed contract: the address by its scheme and host, never its port.
    assert_eq!(err, "http://127.0.0.1 took too long to answer");
    // https:// to a server that speaks plain HTTP.
    let at = says("HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n").await;
    let err = ask(format!("https://{at}/mcp"), 5000).await;
    assert_eq!(err, "the secure connection to https://127.0.0.1 failed");
    // It reads the request and hangs up.
    let at = says("").await;
    let err = ask(format!("http://{at}/mcp"), 5000).await;
    assert_eq!(
        err,
        "http://127.0.0.1 closed the connection without answering"
    );
    // A server error.
    let at =
        says("HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .await;
    let err = ask(format!("http://{at}/mcp"), 5000).await;
    assert_eq!(err, "http://127.0.0.1 had a problem on its side (HTTP 503)");
}

#[test]
fn plain_http_only_to_this_computer() {
    assert!(url_allowed("https://mcp.example.com/x").is_ok());
    assert!(url_allowed("http://127.0.0.1:9/x").is_ok());
    assert!(url_allowed("http://localhost:9/x").is_ok());
    assert!(url_allowed("http://[::1]:9/x").is_ok());
    assert!(url_allowed("http://mcp.example.com/x").is_err());
    assert!(url_allowed("ftp://x/y").is_err());
    assert!(url_allowed("not a url").is_err());
}

#[test]
fn sse_parser_joins_data_lines_and_handles_split_chunks() {
    let mut p = SseParser::default();
    assert!(p.push(b"event: message\r\ndata: {\"a\":").is_empty());
    assert_eq!(
        p.push(b"1}\r\n\r\ndata: x\ndata: y\n\n"),
        vec!["{\"a\":1}", "x\ny"]
    );
    assert!(p.push(b": comment\ndata: tail").is_empty());
    assert_eq!(p.finish(), vec!["tail"]);
}
