//! Streamable HTTP through the actual client. Every test owns the listener for its whole lifetime.
#![allow(clippy::unwrap_used)]

use nova_mcp::client::Client;
use nova_model::servers::{
    Access, Patience, Reach, Ready,
    catalog::{Auth, REGISTRY},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

/// The server may answer with pages of tools, or decline the very first request.
async fn discover(
    path: &str,
    with: Vec<(String, String)>,
    access: Option<Access>,
    read: Option<&str>,
    mut reply: impl FnMut(&str, &Value) -> Option<Value>,
) -> Result<Client, String> {
    let at = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ready = Ready {
        name: "local".into(),
        reach: Reach::Address(format!("http://{}{path}", at.local_addr().unwrap())),
        with,
        access,
        secrets: Vec::new(),
        folder: String::new(),
        tools: Vec::new(),
        reads: true,
        patience: Patience { start: 3000, silent: 3000 },
    };
    let serve = async {
        loop {
            let (way, _) = at.accept().await.unwrap();
            let mut stream = BufReader::new(way);
            let mut head = String::new();
            while stream.read_line(&mut head).await.unwrap() > 2 {}
            let n = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .unwrap()
                .1
                .trim()
                .parse()
                .unwrap();
            let mut body = vec![0; n];
            stream.read_exact(&mut body).await.unwrap();
            let asked: Value = serde_json::from_slice(&body).unwrap();
            let (status, words) = match reply(&head, &asked) {
                None => (
                    "401 Needs sign-in\r\nWWW-Authenticate: Bearer resource_metadata=\"https://mcp.invalid/meta\"",
                    String::new(),
                ),
                Some(_) if asked["id"].is_null() => ("202 Accepted", String::new()),
                Some(result) => ("200 OK", json!({"jsonrpc": "2.0", "id": asked["id"], "result": result}).to_string()),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}",
                words.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    };
    let run = async {
        let client = Client::open(&ready).await?;
        if let Some(id) = read {
            let reads: Vec<_> = client.tools.iter().filter(|tool| nova_mcp::client::allowed(tool, true)).collect();
            assert_eq!(reads.len(), 1, "{id}");
            assert_eq!(reads[0]["name"], "look");
            let value = client.call("look", &json!({"service": id})).await.map_err(|e| e.words())?;
            assert_eq!(value["content"][0]["text"], id);
        }
        Ok(client)
    };
    tokio::select! {
        () = serve => unreachable!(),
        result = run => result,
    }
}

fn hello(request: &Value) -> Value {
    json!({"protocolVersion": request["params"]["protocolVersion"], "capabilities": {"tools": {}}})
}

#[tokio::test]
async fn a_partial_tool_list_is_never_shown_as_a_working_service() {
    for how in ["two", "missing", "endless", "repeat", "duplicate"] {
        let mut calls = 0;
        let result = discover("/mcp", vec![], None, None, |_, asked| {
            if asked["method"] != "tools/list" {
                return Some(hello(asked));
            }
            calls += 1;
            if how == "missing" {
                return Some(json!({}));
            }
            let name = if how == "duplicate" { "one".to_owned() } else { format!("tool{calls}") };
            let mut page = json!({"tools":[{"name":name, "inputSchema":{"type":"object"}}]});
            if calls == 1 || matches!(how, "repeat" | "endless") {
                page["nextCursor"] = if how == "repeat" { "same".into() } else { calls.to_string().into() };
            }
            Some(page)
        })
        .await;
        if how == "two" {
            assert_eq!(result.unwrap().tools.len(), 2);
        } else {
            assert!(result.is_err(), "accepted {how} after {calls} calls");
            assert!(calls <= if how == "endless" { 20 } else { 2 });
        }
    }
}

fn matches_wire(auth: Auth, wire: &str) -> bool {
    matches!(
        (auth, wire),
        (Auth::Bearer, "Bearer")
            | (Auth::Oauth, "OAuth")
            | (Auth::Header, "X-API-Key")
            | (Auth::None, "No auth" | "Public")
    )
}

#[test]
fn the_same_authorization_header_is_not_the_same_sign_in() {
    for (auth, wire) in
        [(Auth::Bearer, "Bearer"), (Auth::Oauth, "OAuth"), (Auth::Header, "X-API-Key"), (Auth::None, "No auth")]
    {
        for candidate in [Auth::Bearer, Auth::Oauth, Auth::Header, Auth::None] {
            assert_eq!(matches_wire(candidate, wire), auth == candidate, "{candidate:?} {wire}");
        }
    }
}

/// Compare the shipped descriptions with the source contracts. Only the listener's address replaces the origin.
#[tokio::test]
async fn every_registry_contract_speaks_to_the_real_client_on_loopback() {
    use std::collections::HashMap;
    use uuid::Uuid;
    let source = include_str!("../../../tools/registry/contracts-v1.tsv");
    let mut contracts = HashMap::new();
    for line in source.lines().skip(1) {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 8);
        assert!(contracts.insert(fields[5], (fields[2], fields[3])).is_none());
    }
    assert!(contracts.len() >= 300);
    let mut checked = 0;
    let began = std::time::Instant::now();
    for entry in REGISTRY.iter() {
        let (url, wire) = contracts.remove(entry.id.as_str()).unwrap();
        assert_eq!(entry.url, url);
        assert!(matches_wire(entry.auth, wire), "{}", entry.id);
        let path = url::Url::parse(&entry.url).unwrap();
        let path = path.path();
        let grant = Uuid::now_v7();
        let value = grant.to_string();
        let bearer = format!("Bearer {value}");
        let access = (entry.auth == Auth::Oauth).then(|| Access { grant, bearer: value.clone() });
        let with = entry.key_header().map(|header| {
            (header.to_string(), if entry.auth == Auth::Bearer { bearer.clone() } else { value.clone() })
        });
        if wire == "OAuth" {
            let first = discover(path, vec![], None, None, |_, _| None).await;
            assert_eq!(first.err().as_deref(), Some("Sign in to use this service."));
        }
        let mut methods = Vec::new();
        let result = discover(path, with.into_iter().collect(), access, Some(&entry.id), |head, asked| {
            assert_eq!(head.split_whitespace().nth(1), Some(path));
            let headers = |name: &str| {
                head.lines()
                    .filter_map(|line| line.split_once(':'))
                    .filter(|(k, _)| k.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.trim())
                    .collect::<Vec<_>>()
            };
            let auth = headers("Authorization");
            let key = headers("X-API-Key");
            let matches = match wire {
                "Bearer" | "OAuth" => auth == [bearer.as_str()] && key.is_empty(),
                "X-API-Key" => key == [value.as_str()] && auth.is_empty(),
                "No auth" | "Public" => key.is_empty() && auth.is_empty(),
                _ => false,
            };
            assert!(matches, "{} does not match {wire}", entry.id);
            let method = asked["method"].as_str().unwrap();
            methods.push(method.to_owned());
            Some(match method {
                "tools/list" => json!({"tools":[
                    {"name":"look","annotations":{"readOnlyHint":true},"inputSchema":{"type":"object"}},
                    {"name":"change","inputSchema":{"type":"object"}}
                ]}),
                "tools/call" => {
                    assert_eq!(asked["params"]["name"], "look");
                    assert_eq!(asked["params"]["arguments"], json!({"service":entry.id}));
                    json!({"content":[{"type":"text","text":entry.id}]})
                }
                _ => hello(asked),
            })
        })
        .await
        .unwrap();
        assert_eq!(methods, ["initialize", "notifications/initialized", "tools/list", "tools/call"]);
        assert_eq!(result.tools[0]["name"], "look");
        checked += 1;
    }
    assert!(contracts.is_empty());
    println!("Checked {checked} service contracts in {} ms", began.elapsed().as_millis());
}
