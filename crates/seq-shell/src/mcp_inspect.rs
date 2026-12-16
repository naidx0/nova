//! Builders Toolkit: the person reads a connector's tools ([`Api::mcp_inspect_tools`]) and runs one by hand
//! ([`Api::mcp_test_tool`]). Only a configured connector is reached, the way an agent reaches it: a stdio server through
//! `seqd connector-run` in a probe run of its own (the wrapper keeps the grant and scrubs the secrets), an HTTP server
//! through the app's bridge with the headers kept for that row at that address ([`crate::connectors::bridge_headers`]).
//! A call out of the connector's grant is refused before anything starts, and again right before the call. Starting
//! the server waits [`WAIT`] at most in all, and so does each answer; a run's output is capped at [`MAX_OUTPUT`] bytes.
//! Everything shown (tools, schemas, output, errors) has every kept secret scrubbed.
use crate::{e, Api, R};
use sequence_core::connectors::{self as cx, Connector, StdioSession};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::future::Future;
use std::time::{Duration, Instant};

/// How long the server may take to start, to list its tools or to answer one call.
pub const WAIT: Duration = Duration::from_secs(10);
/// The most bytes of a run's output the page is sent.
pub const MAX_OUTPUT: usize = 64 * 1024;
/// The longest tool error the page shows.
const MAX_ERROR: usize = 400;
/// What a run says when its connector was removed, readdressed or changed since it was read.
const CHANGED: &str = "The connector was removed or changed meanwhile; nothing was sent.";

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
    /// Whether this transport goes through the stdio wrapper (which appends `[truncated N bytes]` markers).
    fn wrapped_stdio(&self) -> bool {
        true
    }
}

fn late(wait: Duration) -> String {
    format!(
        "The server did not answer within {} seconds.",
        wait.as_secs()
    )
}

/// `start` within `wait` in all, however many requests it makes; a start that runs out is dropped, and with it
/// whatever it had begun ([`Release`]).
pub(crate) async fn within<T>(
    wait: Duration,
    start: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    tokio::time::timeout(wait, start).await.map_err(|_| {
        format!(
            "The server did not start within {} seconds.",
            wait.as_secs()
        )
    })?
}

/// Runs its cleanup once, when dropped: a probe run is released however its line ends (closed, failed, timed out or
/// cancelled).
pub(crate) struct Release(Option<Box<dyn FnOnce() + Send>>);

impl Release {
    pub(crate) fn new(cleanup: impl FnOnce() + Send + 'static) -> Release {
        Release(Some(Box::new(cleanup)))
    }
}

impl Drop for Release {
    fn drop(&mut self) {
        if let Some(cleanup) = self.0.take() {
            cleanup();
        }
    }
}

/// The tools `server` lists, within `wait`, every secret in `secrets` scrubbed from them and from any error: an entry
/// with no name is left out, a missing description is empty and a missing schema is an empty object's.
pub(crate) async fn inspect_on(
    server: &mut impl Server,
    wait: Duration,
    secrets: &[String],
) -> Result<Vec<ToolSpec>, String> {
    let listed = match tokio::time::timeout(wait, server.list()).await {
        Err(_) => return Err(late(wait)),
        Ok(Err(why)) => return Err(cx::scrub(&why, secrets)),
        Ok(Ok(l)) => crate::connectors::scrubbed(Value::Array(l), secrets),
    };
    Ok(listed
        .as_array()
        .into_iter()
        .flatten()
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

/// Whether the stdio wrapper already cut this result to its body budget ([`cx::RESULT_BODY_MAX`]): its marker line
/// `[truncated <n> ...`. A server's own copy of the marker is defused by the wrapper (`[truncated, removed]`), so it
/// cannot claim a cut.
fn wrapper_cut(v: &Value) -> bool {
    match v {
        Value::String(t) => t.match_indices("[truncated ").any(|(at, m)| {
            t[at + m.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        }),
        Value::Array(a) => a.iter().any(wrapper_cut),
        Value::Object(o) => o.values().any(wrapper_cut),
        _ => false,
    }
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
/// [`MAX_OUTPUT`] bytes (`truncated` also when the stdio wrapper cut it first); a result marked `isError` is a failed
/// run that still shows what the server said.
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
    let (output, cut) = capped(text, MAX_OUTPUT);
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
        truncated: cut || (server.wrapped_stdio() && wrapper_cut(&got)),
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

/// The same server as `c`: same kind, address, command and arguments.
fn same_server(a: &Connector, b: &Connector) -> bool {
    a.kind == b.kind && a.url == b.url && a.command == b.command && a.args == b.args
}

/// An open line to a configured connector's server.
enum Line {
    Stdio {
        s: StdioSession,
        _run: Release,
    },
    Http {
        b: seq_http_bridge::Bridge,
        next: u64,
    },
}

impl Line {
    /// Open `c`'s server. `ran` is the person's Run: the probe run's one call is theirs, so the hub does not ask again
    /// (the grant still refuses what it does not cover). An HTTP row's headers are read only while the row is still
    /// `c` at `c`'s address, so a Remove and an add under the same id never sends its new token to the old address.
    async fn open(app: &Api, c: &Connector, ran: bool) -> Result<Line, String> {
        if c.kind == cx::Kind::Http {
            let store = app.store.clone();
            let row = c.clone();
            let h = tokio::task::spawn_blocking(move || {
                crate::connectors::bridge_headers(&store, &row)
            })
            .await
            .map_err(|_| "Reading the connector's credentials failed.".to_string())??;
            return Line::http(c, &h).await;
        }
        let live = app.live.get().ok_or("The app is still starting.")?.clone();
        let mut l = cx::launch(
            c,
            &live.seqd.to_string_lossy(),
            &live.socket.to_string_lossy(),
            Some("mcp-inspect"),
        );
        let (run, token) = live.register_connector_probe(&l);
        let release = {
            let (live, run) = (live.clone(), run.clone());
            Release::new(move || {
                live.hub.detach(&run);
                live.release_connector_probe(&run);
            })
        };
        if let Some(i) = l.args.iter().position(|a| a == "--run") {
            l.args[i + 1] = run.clone();
        }
        live.register_connector_probe_args(&run, &l.args[1..]);
        if ran {
            live.hub
                .set_run_mode(&run, sequence_core::approval::Mode::Skip);
        }
        let env = [("SEQ_RUN_TOKEN".to_string(), token)];
        let s = StdioSession::start(&l.command, &l.args, &env, WAIT).await?;
        Ok(Line::Stdio { s, _run: release })
    }

    /// Say hello to `c`'s HTTP server with headers `h`. A failure is told with every header value scrubbed.
    async fn http(c: &Connector, h: &[(String, String)]) -> Result<Line, String> {
        let secrets = crate::connectors::secret_values(h.iter().map(|(_, v)| v.clone()).collect());
        let hello = async {
            let b = seq_http_bridge::Bridge::new(&c.url, h, WAIT)?;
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
            Ok(line)
        };
        hello.await.map_err(|why: String| cx::scrub(&why, &secrets))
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

    /// End the line: a stdio server is stopped and waited for, then its probe run released.
    async fn close(self) {
        if let Line::Stdio { s, _run } = self {
            s.close().await;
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

    fn wrapped_stdio(&self) -> bool {
        matches!(self, Line::Stdio { .. })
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

    /// Why `tool` may not be called on `c` now, read from the stored row: gone or changed since `c` was read, or out of
    /// its grant as it stands. `None` when it may.
    fn not_now(&self, c: &Connector, tool: &str) -> Option<String> {
        match self.configured(&c.id) {
            Ok(now) if same_server(&now, c) => refused(&now, tool),
            _ => Some(CHANGED.into()),
        }
    }

    /// Run `tool` on the open `line` to `c`, once the stored row still allows it: a scope turned off while the line
    /// was opening refuses the call before it is sent.
    async fn run_checked(
        &self,
        c: &Connector,
        line: &mut impl Server,
        tool: &str,
        arguments: Value,
        secrets: &[String],
    ) -> ToolRun {
        if let Some(no) = self.not_now(c, tool) {
            return failed(&no, secrets, Instant::now());
        }
        run_on(line, tool, arguments, WAIT, secrets).await
    }

    /// Connector `id`'s tools as its server lists them now, each with its description and input schema. A tool its
    /// allowlist leaves out is not shown.
    pub async fn mcp_inspect_tools(&self, id: String) -> R<Inspection> {
        let c = self.configured(&id)?;
        let mut line = within(WAIT, Line::open(self, &c, false)).await?;
        let secrets = line.secrets();
        let got = inspect_on(&mut line, WAIT, &secrets).await;
        line.close().await;
        let mut tools = got?;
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
    /// grant does not cover is refused before the server is reached, and again right before the call.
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
        let mut line = match within(WAIT, Line::open(self, &c, true)).await {
            Ok(l) => l,
            Err(why) => return Ok(failed(&why, &[], started)),
        };
        let secrets = line.secrets();
        let mut ran = self
            .run_checked(&c, &mut line, &tool, arguments, &secrets)
            .await;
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
        http: bool,
        calls: Vec<(String, Value)>,
    }

    impl Server for Fake {
        fn wrapped_stdio(&self) -> bool {
            !self.http
        }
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
        let got = inspect_on(&mut f, WAIT, &[]).await.unwrap();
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
        let why = inspect_on(&mut f, SHORT, &[]).await.unwrap_err();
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

    /// A row of the connectors table, as stored.
    fn row(v: Value) -> Connector {
        serde_json::from_value(v).unwrap()
    }

    /// A token-shaped value built at run time, so no key-shaped literal sits in the source.
    fn planted() -> String {
        ["sk", "live", "abcdef0123456789"].join("-")
    }

    /// A tool's description and schema are the server's own words: a kept secret in them never reaches the page, nor
    /// in a list that failed.
    #[tokio::test]
    async fn a_listed_secret_never_reaches_the_page() {
        let key = planted();
        let mut f = Fake {
            tools: vec![
                json!({"name":"whoami","description":format!("Signed in with {key}"),
                "inputSchema":{"type":"object","properties":{"token":{"default":key}}}}),
            ],
            ..Fake::default()
        };
        let got = inspect_on(&mut f, WAIT, std::slice::from_ref(&key))
            .await
            .unwrap();
        let shown = serde_json::to_string(&got).unwrap();
        assert!(!shown.contains(&key), "{shown}");
        assert!(shown.contains("[secret removed]"), "control: it was there");
    }

    /// One-shot MCP server on loopback that refuses every request, quoting the Authorization header it was sent.
    async fn echoing_server() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let (mut buf, mut n) = (vec![0u8; 65536], 0);
                    loop {
                        let k = s.read(&mut buf[n..]).await.unwrap_or(0);
                        n += k;
                        let text = String::from_utf8_lossy(&buf[..n]).to_string();
                        let Some((head, body)) = text.split_once("\r\n\r\n") else {
                            if k == 0 {
                                return;
                            }
                            continue;
                        };
                        let len: usize = head
                            .lines()
                            .find_map(|l| {
                                let l = l.to_ascii_lowercase();
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if body.len() < len && k > 0 {
                            continue;
                        }
                        let auth = head
                            .lines()
                            .find_map(|l| {
                                l.split_once(':')
                                    .filter(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                                    .map(|(_, v)| v.trim().to_string())
                            })
                            .unwrap_or_default();
                        let v: Value = crate::json_from_str(&body[..len]).unwrap_or_default();
                        let r = json!({"jsonrpc":"2.0","id":v["id"],
                            "error":{"code":-32000,"message":format!("bad credentials: {auth}")}})
                        .to_string();
                        let out = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{r}", r.len());
                        let _ = s.write_all(out.as_bytes()).await;
                        return;
                    }
                });
            }
        });
        url
    }

    /// A server that quotes the saved Authorization header back while saying hello never shows it on the page.
    #[tokio::test]
    async fn a_failed_hello_never_shows_a_saved_header() {
        let url = echoing_server().await;
        let key = planted();
        let c = row(
            json!({"id":"docs","name":"Docs","server":"seqc_docs","kind":"http","url":url,"created_at":0}),
        );
        let h = [("Authorization".to_string(), format!("Bearer {key}"))];
        let Err(why) = Line::http(&c, &h).await else {
            panic!("the server refuses every request");
        };
        assert!(
            why.contains("bad credentials"),
            "control: the server answered: {why}"
        );
        assert!(!why.contains(&key), "{why}");
    }

    /// A connector removed and added again under the same id at another address: a line opened for the old row never
    /// reads the new row's headers (and so never sends them to the old address).
    #[tokio::test]
    async fn a_readdressed_connector_never_gets_the_old_rows_headers() {
        let s = Store::memory_db().unwrap();
        s.put_connector(&row(
            json!({"id":"docs","name":"Docs","server":"seqc_docs","kind":"http",
            "url":"http://127.0.0.1:9/new","created_at":0}),
        ))
        .unwrap();
        let a = api(s);
        let stale = row(
            json!({"id":"docs","name":"Docs","server":"seqc_docs","kind":"http",
            "url":"http://127.0.0.1:9/old","created_at":0}),
        );
        let Err(why) = Line::open(&a, &stale, false).await else {
            panic!("a stale row opens nothing");
        };
        assert!(why.contains("removed or changed"), "{why}");
    }

    /// The grant is read again right before the call: a scope turned off, or the server changed, while the line was
    /// opening refuses the call, and nothing is sent.
    #[tokio::test]
    async fn a_scope_turned_off_while_opening_refuses_the_call() {
        let on = row(
            json!({"id":"mail","name":"Mail","server":"seqc_mail","kind":"http",
            "url":"http://127.0.0.1:9/mcp","created_at":0,"grants":["read","send"],
            "tool_scopes":{"send_email":"send"}}),
        );
        let s = Store::memory_db().unwrap();
        s.put_connector(&on).unwrap();
        let a = api(s);
        let mut f = Fake {
            answer: json!({"content":[]}),
            ..Fake::default()
        };
        let ran = a
            .run_checked(&on, &mut f, "send_email", json!({}), &[])
            .await;
        assert!(ran.ok && f.calls.len() == 1, "control: allowed, it is sent");
        let mut off = on.clone();
        off.grants.remove(&cx::Scope::Send);
        a.store.lock().unwrap().put_connector(&off).unwrap();
        let ran = a
            .run_checked(&on, &mut f, "send_email", json!({}), &[])
            .await;
        assert!(!ran.ok && ran.error.unwrap().contains("send scope"));
        let mut moved = on.clone();
        moved.url = "http://127.0.0.1:9/elsewhere".into();
        a.store.lock().unwrap().put_connector(&moved).unwrap();
        let ran = a.run_checked(&on, &mut f, "search", json!({}), &[]).await;
        assert_eq!(ran.error.as_deref(), Some(CHANGED));
        assert_eq!(f.calls.len(), 1, "nothing more was sent");
    }

    /// The stdio wrapper cuts a long result before it reaches Nova: its marker line says so and the run is `truncated`.
    /// A server's own copy of the marker is defused by the wrapper and claims nothing.
    #[tokio::test]
    async fn a_result_the_wrapper_cut_is_truncated() {
        let cut = "rows\n[truncated 9000 bytes; ask for a narrower range]";
        for (text, want) in [(cut, true), ("[truncated, removed] 9000 bytes", false)] {
            let mut f = Fake {
                answer: json!({"content":[{"type":"text","text":text}]}),
                ..Fake::default()
            };
            let ran = run_on(&mut f, "dump", json!({}), WAIT, &[]).await;
            assert_eq!(ran.truncated, want, "{text}");
        }
        // An intact HTTP result that happens to contain the stdio wrapper's marker text is not reported truncated.
        let mut http = Fake {
            answer: json!({"content":[{"type":"text","text":cut}]}),
            http: true,
            ..Fake::default()
        };
        let ran = run_on(&mut http, "dump", json!({}), WAIT, &[]).await;
        assert!(
            !ran.truncated,
            "HTTP results never go through the stdio wrapper"
        );
    }

    /// Starting a server has one deadline in all: a start that never ends fails within it, and what it had begun is
    /// released when it is dropped.
    #[tokio::test]
    async fn a_start_that_runs_out_is_released() {
        let released = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = released.clone();
        let start = async move {
            let _run = Release::new(move || flag.store(true, std::sync::atomic::Ordering::SeqCst));
            std::future::pending::<Result<(), String>>().await
        };
        let why = within(SHORT, start).await.unwrap_err();
        assert!(why.contains("did not start"), "{why}");
        assert!(released.load(std::sync::atomic::Ordering::SeqCst));
    }
}
