//! Builders Toolkit: the person reads a connector's tools ([`Api::mcp_inspect_tools`]) and runs one by hand
//! ([`Api::mcp_test_tool`]). Only a configured connector is reached, the way an agent reaches it: a stdio server through
//! `seqd connector-run` in a probe run of its own (the wrapper keeps the grant and scrubs the secrets), an HTTP server
//! through the app's bridge with its kept headers. A call out of the connector's grant is refused before anything
//! starts. Every answer waits [`WAIT`] at most, and a run's output is capped at [`MAX_OUTPUT`] bytes.
use crate::{e, Api, R};
use sequence_core::connectors::{self as cx, Connector, StdioSession};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// How long the server may take to start, to list its tools or to answer one call.
pub const WAIT: Duration = Duration::from_secs(10);
/// The most bytes of a run's output the page is sent.
pub const MAX_OUTPUT: usize = 64 * 1024;
/// The longest tool error the page shows.
const MAX_ERROR: usize = 400;

/// One tool as its server lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
}

/// A connector's tools ([`Api::mcp_inspect_tools`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inspection {
    pub id: String,
    pub name: String,
    pub tools: Vec<ToolSpec>,
}

/// One run of a tool ([`Api::mcp_test_tool`]): the whole result as JSON text, or why it failed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolRun {
    pub ok: bool,
    pub output: String,
    pub truncated: bool,
    pub error: Option<String>,
    pub ms: u64,
}

/// An open line to one server.
pub(crate) trait Server {
    /// Every `tools/list` entry, as sent.
    async fn list(&mut self) -> Result<Vec<Value>, String>;
    /// The whole `tools/call` result.
    async fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String>;
}

fn late(wait: Duration) -> String {
    format!(
        "The server did not answer within {} seconds.",
        wait.as_secs()
    )
}

/// The tools `server` lists, within `wait`: an entry with no name is left out, a missing description is empty and a
/// missing schema is an empty object's.
pub(crate) async fn inspect_on(
    server: &mut impl Server,
    wait: Duration,
) -> Result<Vec<ToolSpec>, String> {
    let listed = tokio::time::timeout(wait, server.list())
        .await
        .map_err(|_| late(wait))??;
    Ok(listed
        .into_iter()
        .filter_map(|t| {
            Some(ToolSpec {
                name: t["name"].as_str().filter(|n| !n.is_empty())?.to_string(),
                description: t["description"].as_str().unwrap_or_default().to_string(),
                input_schema: match t.get("inputSchema") {
                    Some(s) if s.is_object() => s.clone(),
                    _ => json!({"type": "object"}),
                },
            })
        })
        .collect())
}

/// `text` cut to at most `max` bytes on a character boundary, and whether it was cut.
fn capped(mut text: String, max: usize) -> (String, bool) {
    if text.len() <= max {
        return (text, false);
    }
    let mut at = max;
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    text.truncate(at);
    (text, true)
}

/// `arguments` as a tool call takes them: an object, or nothing as an empty one.
fn arguments_of(arguments: Value) -> Result<Value, String> {
    match arguments {
        Value::Null => Ok(json!({})),
        a @ Value::Object(_) => Ok(a),
        _ => Err("Arguments must be a JSON object.".into()),
    }
}

/// A failed run: nothing to show but why.
fn failed(why: &str, secrets: &[String], started: Instant) -> ToolRun {
    ToolRun {
        ok: false,
        output: String::new(),
        truncated: false,
        error: Some(capped(cx::scrub(why, secrets), MAX_ERROR).0),
        ms: started.elapsed().as_millis() as u64,
    }
}

/// Call `tool` on `server` within `wait`. The result is pretty JSON with every secret in `secrets` removed, capped at
/// [`MAX_OUTPUT`] bytes; a result marked `isError` is a failed run that still shows what the server said.
pub(crate) async fn run_on(
    server: &mut impl Server,
    tool: &str,
    arguments: Value,
    wait: Duration,
    secrets: &[String],
) -> ToolRun {
    let started = Instant::now();
    let got = match tokio::time::timeout(wait, server.call(tool, arguments)).await {
        Err(_) => return failed(&late(wait), secrets, started),
        Ok(Err(why)) => return failed(&why, secrets, started),
        Ok(Ok(r)) => crate::connectors::scrubbed(r, secrets),
    };
    let text = serde_json::to_string_pretty(&got).unwrap_or_default();
    let (output, truncated) = capped(text, MAX_OUTPUT);
    let error = (got["isError"] == json!(true)).then(|| {
        let said = got["content"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|c| c["text"].as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or("The tool failed.");
        capped(said.to_string(), MAX_ERROR).0
    });
    ToolRun {
        ok: error.is_none(),
        output,
        truncated,
        error,
        ms: started.elapsed().as_millis() as u64,
    }
}

/// What `c`'s grant says of a call to `tool`: `None` when it may be called, else the refusal's words.
fn refused(c: &Connector, tool: &str) -> Option<String> {
    let no: Value = crate::json_from_str(&cx::refusal(c, &json!(0), tool)?).ok()?;
    let said = no["result"]["content"][0]["text"]
        .as_str()
        .or(no["error"]["message"].as_str());
    Some(
        said.unwrap_or("The connector's grant refuses this tool.")
            .to_string(),
    )
}

/// An open line to a configured connector's server.
enum Line {
    Stdio {
        s: StdioSession,
        run: String,
        live: std::sync::Arc<crate::live::Live>,
    },
    Http {
        b: seq_http_bridge::Bridge,
        next: u64,
    },
}

impl Line {
    /// Open `c`'s server. `ran` is the person's Run: the probe run's one call is theirs, so the hub does not ask again
    /// (the grant still refuses what it does not cover).
    async fn open(app: &Api, c: &Connector, ran: bool) -> Result<Line, String> {
        if c.kind == cx::Kind::Http {
            let h = crate::connectors::header_secrets(&*seq_vault::default_store(), c)?;
            let b = seq_http_bridge::Bridge::new(&c.url, &h, WAIT)?;
            let mut line = Line::Http { b, next: 0 };
            line.request(
                "initialize",
                json!({"protocolVersion":"2025-06-18","capabilities":{},
                "clientInfo":{"name":"sequence","version":"1"}}),
            )
            .await?;
            if let Line::Http { b, .. } = &line {
                b.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
                    .await?;
            }
            return Ok(line);
        }
        let live = app.live.get().ok_or("The app is still starting.")?.clone();
        let mut l = cx::launch(
            c,
            &live.seqd.to_string_lossy(),
            &live.socket.to_string_lossy(),
            Some("mcp-inspect"),
        );
        let (run, token) = live.register_connector_probe(&l);
        if let Some(i) = l.args.iter().position(|a| a == "--run") {
            l.args[i + 1] = run.clone();
        }
        live.register_connector_probe_args(&run, &l.args[1..]);
        if ran {
            live.hub
                .set_run_mode(&run, sequence_core::approval::Mode::Skip);
        }
        let env = [("SEQ_RUN_TOKEN".to_string(), token)];
        match StdioSession::start(&l.command, &l.args, &env, WAIT).await {
            Ok(s) => Ok(Line::Stdio { s, run, live }),
            Err(why) => {
                live.hub.detach(&run);
                live.release_connector_probe(&run);
                Err(why)
            }
        }
    }

    /// An HTTP request's result, or the server's error.
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let Line::Http { b, next } = self else {
            return Err("not an HTTP line".into());
        };
        *next += 1;
        let id = *next;
        let got = b
            .send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        let r = got
            .into_iter()
            .find(|m| m["id"] == json!(id))
            .ok_or("The server did not answer.")?;
        if let Some(e) = r.get("error") {
            return Err(format!(
                "The server refused: {}",
                e["message"].as_str().unwrap_or("error")
            ));
        }
        Ok(r["result"].clone())
    }

    /// What the line's answers must never show: an HTTP connector's headers (the stdio wrapper scrubs its own).
    fn secrets(&self) -> Vec<String> {
        match self {
            Line::Http { b, .. } => crate::connectors::bridge_secrets(b),
            Line::Stdio { .. } => vec![],
        }
    }

    async fn close(self) {
        if let Line::Stdio { s, run, live } = self {
            s.close().await;
            live.hub.detach(&run);
            live.release_connector_probe(&run);
        }
    }
}

impl Server for Line {
    async fn list(&mut self) -> Result<Vec<Value>, String> {
        if let Line::Stdio { s, .. } = self {
            return s.tools(WAIT).await;
        }
        let mut all = vec![];
        let mut cursor: Option<String> = None;
        for _ in 0..20 {
            let params = cursor.map_or_else(|| json!({}), |c| json!({ "cursor": c }));
            let r = self.request("tools/list", params).await?;
            all.extend(r["tools"].as_array().into_iter().flatten().cloned());
            cursor = r["nextCursor"].as_str().map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        Ok(all)
    }

    async fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
        if let Line::Stdio { s, .. } = self {
            return s.call_result(tool, arguments, WAIT).await;
        }
        self.request("tools/call", json!({"name": tool, "arguments": arguments}))
            .await
    }
}

impl Api {
    /// The configured connector `id`: never a command or address the caller names.
    fn configured(&self, id: &str) -> R<Connector> {
        self.store
            .lock()
            .map_err(e)?
            .connector(id)
            .map_err(e)?
            .ok_or_else(|| "That connector is gone.".into())
    }

    /// Connector `id`'s tools as its server lists them now, each with its description and input schema. A tool its
    /// allowlist leaves out is not shown.
    pub async fn mcp_inspect_tools(&self, id: String) -> R<Inspection> {
        let c = self.configured(&id)?;
        let mut line = Line::open(self, &c, false).await?;
        let got = inspect_on(&mut line, WAIT).await;
        let secrets = line.secrets();
        line.close().await;
        let mut tools = got.map_err(|why| cx::scrub(&why, &secrets))?;
        if let Some(allow) = cx::allowlist(&c) {
            tools.retain(|t| allow.iter().any(|(n, _)| *n == t.name));
        }
        Ok(Inspection {
            id: c.id,
            name: c.name,
            tools,
        })
    }

    /// Run `tool` on connector `id` with `arguments` (a JSON object), the person's own call. A tool the connector's
    /// grant does not cover is refused before the server is reached.
    pub async fn mcp_test_tool(&self, id: String, tool: String, arguments: Value) -> R<ToolRun> {
        let c = self.configured(&id)?;
        let tool = tool.trim().to_string();
        if tool.is_empty() {
            return Err("Name a tool to run.".into());
        }
        let arguments = arguments_of(arguments)?;
        let started = Instant::now();
        if let Some(no) = refused(&c, &tool) {
            return Ok(failed(&no, &[], started));
        }
        let mut line = match Line::open(self, &c, true).await {
            Ok(l) => l,
            Err(why) => return Ok(failed(&why, &[], started)),
        };
        let secrets = line.secrets();
        let mut ran = run_on(&mut line, &tool, arguments, WAIT, &secrets).await;
        line.close().await;
        ran.ms = started.elapsed().as_millis() as u64;
        Ok(ran)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::sync::Mutex;
    use sequence_core::Store;
    use std::sync::Arc;

    /// An in-memory MCP server: `tools` is its list, `answer` its reply to every call; `hang` never answers.
    #[derive(Default)]
    struct Fake {
        tools: Vec<Value>,
        answer: Value,
        hang: bool,
        calls: Vec<(String, Value)>,
    }

    impl Server for Fake {
        async fn list(&mut self) -> Result<Vec<Value>, String> {
            if self.hang {
                std::future::pending::<()>().await;
            }
            Ok(self.tools.clone())
        }
        async fn call(&mut self, tool: &str, arguments: Value) -> Result<Value, String> {
            self.calls.push((tool.into(), arguments));
            if self.hang {
                std::future::pending::<()>().await;
            }
            Ok(self.answer.clone())
        }
    }

    const SHORT: Duration = Duration::from_millis(50);

    #[tokio::test]
    async fn inspect_lists_each_tool_with_its_description_and_schema() {
        let schema = json!({"type":"object","properties":{"q":{"type":"string"}},"required":["q"]});
        let mut f = Fake {
            tools: vec![
                json!({"name":"search","description":"Find things.","inputSchema":schema}),
                json!({"name":"ping"}),
                json!({"description":"no name, left out"}),
                json!({"name":"","inputSchema":{}}),
            ],
            ..Fake::default()
        };
        let got = inspect_on(&mut f, WAIT).await.unwrap();
        assert_eq!(
            got,
            vec![
                ToolSpec {
                    name: "search".into(),
                    description: "Find things.".into(),
                    input_schema: schema
                },
                ToolSpec {
                    name: "ping".into(),
                    description: String::new(),
                    input_schema: json!({"type":"object"})
                },
            ]
        );
        assert_eq!(
            serde_json::to_value(&got[0]).unwrap()["inputSchema"]["required"],
            json!(["q"]),
            "the page reads MCP's own key"
        );
    }

    #[tokio::test]
    async fn a_server_that_never_lists_fails_within_the_wait() {
        let mut f = Fake {
            hang: true,
            ..Fake::default()
        };
        let why = inspect_on(&mut f, SHORT).await.unwrap_err();
        assert!(why.contains("did not answer"), "{why}");
    }

    #[tokio::test]
    async fn a_run_sends_the_arguments_and_shows_the_whole_result() {
        let mut f = Fake {
            answer: json!({"content":[{"type":"text","text":"3 results"}],"structuredContent":{"n":3}}),
            ..Fake::default()
        };
        let ran = run_on(&mut f, "search", json!({"q":"nova"}), WAIT, &[]).await;
        assert_eq!(f.calls, vec![("search".to_string(), json!({"q":"nova"}))]);
        assert!(ran.ok && ran.error.is_none() && !ran.truncated, "{ran:?}");
        let shown: Value = serde_json::from_str(&ran.output).unwrap();
        assert_eq!(shown["structuredContent"]["n"], 3);
    }

    #[tokio::test]
    async fn a_tool_error_is_a_failed_run_that_says_why() {
        let mut f = Fake {
            answer: json!({"isError":true,"content":[{"type":"text","text":"q is required"}]}),
            ..Fake::default()
        };
        let ran = run_on(&mut f, "search", json!({}), WAIT, &[]).await;
        assert!(!ran.ok);
        assert_eq!(ran.error.as_deref(), Some("q is required"));
        assert!(
            ran.output.contains("q is required"),
            "the result still shows"
        );
    }

    #[tokio::test]
    async fn a_call_that_never_answers_fails_within_the_wait() {
        let mut f = Fake {
            hang: true,
            ..Fake::default()
        };
        let ran = run_on(&mut f, "search", json!({}), SHORT, &[]).await;
        assert!(!ran.ok);
        assert!(ran.error.unwrap().contains("did not answer"));
    }

    #[tokio::test]
    async fn a_large_result_is_capped_on_a_character_boundary() {
        let mut f = Fake {
            answer: json!({"content":[{"type":"text","text":"é".repeat(MAX_OUTPUT)}]}),
            ..Fake::default()
        };
        let ran = run_on(&mut f, "dump", json!({}), WAIT, &[]).await;
        assert!(ran.ok && ran.truncated);
        assert!(ran.output.len() <= MAX_OUTPUT && ran.output.len() > MAX_OUTPUT - 4);
    }

    #[tokio::test]
    async fn a_secret_never_reaches_the_page() {
        // Built at run time, so no key-shaped literal sits in the source.
        let planted = ["sk", "live", "0123456789"].join("-");
        let mut f = Fake {
            answer: json!({"isError":true,"content":[{"type":"text","text":format!("bad key {planted}")}]}),
            ..Fake::default()
        };
        let ran = run_on(
            &mut f,
            "whoami",
            json!({}),
            WAIT,
            std::slice::from_ref(&planted),
        )
        .await;
        assert!(!ran.output.contains(&planted), "{}", ran.output);
        assert!(!ran.error.as_deref().unwrap().contains(&planted));
        assert!(
            ran.output.contains("[secret removed]"),
            "control: it was there"
        );
    }

    #[test]
    fn arguments_are_an_object() {
        assert_eq!(arguments_of(Value::Null).unwrap(), json!({}));
        assert_eq!(arguments_of(json!({"a":1})).unwrap(), json!({"a":1}));
        for bad in [json!([1]), json!("x"), json!(3)] {
            assert!(arguments_of(bad).is_err());
        }
    }

    fn api(store: Store) -> Api {
        Api {
            store: Arc::new(Mutex::new(store)),
            trace_db_path: None,
            hub: sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
            socket: std::path::PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    /// Nothing but a configured connector is ever reached: an unknown id starts nothing and says so.
    #[tokio::test]
    async fn an_unknown_connector_is_refused() {
        let a = api(Store::memory_db().unwrap());
        let why = a.mcp_inspect_tools("npx".into()).await.unwrap_err();
        assert_eq!(why, "That connector is gone.");
        let why = a
            .mcp_test_tool("npx".into(), "x".into(), json!({}))
            .await
            .unwrap_err();
        assert_eq!(why, "That connector is gone.");
    }

    /// A tool the connector's grant leaves off is refused before the server is reached (its address answers nothing).
    #[tokio::test]
    async fn a_tool_out_of_the_grant_is_refused_before_the_server() {
        let s = Store::memory_db().unwrap();
        let c: Connector =
            serde_json::from_value(json!({"id":"mail","name":"Mail","server":"seqc_mail",
            "kind":"http","url":"http://127.0.0.1:9/mcp","created_at":0,"grants":["read"],
            "tool_scopes":{"send_email":"send"}}))
            .unwrap();
        s.put_connector(&c).unwrap();
        let a = api(s);
        let ran = a
            .mcp_test_tool("mail".into(), "send_email".into(), json!({"to":"a@b.c"}))
            .await
            .unwrap();
        assert!(!ran.ok);
        let why = ran.error.unwrap();
        assert!(why.contains("send scope"), "{why}");
        let bad = a
            .mcp_test_tool("mail".into(), "send_email".into(), json!([]))
            .await;
        assert!(bad.is_err(), "arguments are checked before anything else");
    }
}
