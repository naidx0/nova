//! The HTTP connector bridge: a Streamable HTTP MCP client that lives in the app process only.
//!
//! An agent always gets a connector as a stdio server (`seqd connector-run`). For an HTTP connector (`--url`) the
//! wrapper cannot talk to the network itself (seq-guards `no_network_crate_reaches_seqd`), so it hands each JSON-RPC
//! message to the app over the harness socket (op `connector_http`), and the app sends it with a [`Bridge`]:
//!
//! - one `POST` per message, `Accept: application/json, text/event-stream`, the connector's header secrets (read from
//!   the OS credential store by the app, never passed through seqd), and `Mcp-Session-Id` once the server gave one;
//! - a JSON reply (one message or a batch) or an event stream (`data:` lines, read until the reply to the request
//!   arrives or the stream ends) both come back as a list of messages; `202 Accepted` is an empty list;
//! - a `401` keeps its `WWW-Authenticate` challenge ([`Bridge::challenge`]), where the MCP sign-in starts;
//! - plain `http://` is refused except for loopback hosts, so a header secret never crosses the network unencrypted.
pub mod relay;

use futures_util::StreamExt;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE};
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::sync::MutexGuard;
use std::time::Duration;

/// A lock a panic while it was held does not poison: a bridge and the bridges stay usable.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The protocol version the bridge announces.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
/// Biggest reply body read (JSON or event stream), so a hostile server cannot fill memory.
pub const MAX_BODY: usize = 8 * 1024 * 1024;
/// Default time for one request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
const SESSION: &str = "mcp-session-id";

fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Whether `url` may carry secrets: `https://` anywhere, `http://` only to a loopback host.
pub fn url_allowed(url: &str) -> Result<reqwest::Url, String> {
    let u = reqwest::Url::parse(url).map_err(|e| format!("not a URL: {e}"))?;
    match u.scheme() {
        "https" => Ok(u),
        "http" => {
            let local = match u.host() {
                Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
                Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
                Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
                None => false,
            };
            if local {
                Ok(u)
            } else {
                Err(
                    "an HTTP connector must use https:// (plain http:// only to this computer)"
                        .into(),
                )
            }
        }
        s => Err(format!("an HTTP connector cannot use {s}://")),
    }
}

/// GET `url` (https, or plain http to this computer) and read at most `max` bytes: a redirect is followed only to
/// another https address, at most 5 times; a body over `max` is refused, not cut.
pub async fn get_capped(url: &str, max: usize, timeout: Duration) -> Result<Vec<u8>, String> {
    install_crypto();
    let url = url_allowed(url)?;
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::custom(|a| {
            if a.previous().len() >= 5 || a.url().scheme() != "https" {
                a.stop()
            } else {
                a.follow()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let mut res = client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| format!("{}: {e}", url.host_str().unwrap_or("")))?;
    if !res.status().is_success() {
        return Err(format!(
            "{} answered {}",
            url.host_str().unwrap_or(""),
            res.status()
        ));
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if body.len() + chunk.len() > max {
            return Err(format!(
                "{} sent more than {max} bytes",
                url.host_str().unwrap_or("")
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// What [`call_json`] sends: nothing, a JSON body, or a form (an OAuth token refresh).
pub enum Body {
    None,
    Json(serde_json::Value),
    Form(Vec<(String, String)>),
}

/// One https request whose answer is JSON: no redirect is followed (a credential never goes where it was not sent), a
/// status other than 2xx is an error, and a body over [`MAX_BODY`] is refused. `bearer` goes in `Authorization`.
pub async fn call_json(
    post: bool,
    url: &str,
    bearer: Option<&str>,
    headers: &[(&str, &str)],
    body: Body,
    timeout: Duration,
) -> Result<serde_json::Value, String> {
    install_crypto();
    let url = url_allowed(url)?;
    let host = url.host_str().unwrap_or("").to_string();
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = if post {
        client.post(url)
    } else {
        client.get(url)
    };
    if let Some(t) = bearer {
        req = req.bearer_auth(t);
    }
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    req = match body {
        Body::None => req,
        Body::Json(v) => req
            .header(CONTENT_TYPE, "application/json")
            .body(v.to_string()),
        Body::Form(pairs) => {
            let mut form = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in &pairs {
                form.append_pair(k, v);
            }
            req.header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(form.finish())
        }
    };
    let mut res = req
        .send()
        .await
        .map_err(|e| format!("{host}: {}", e.without_url()))?;
    if !res.status().is_success() {
        return Err(format!("{host} answered {}", res.status()));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|e| e.to_string())? {
        if buf.len() + chunk.len() > MAX_BODY {
            return Err(format!("{host} sent more than {MAX_BODY} bytes"));
        }
        buf.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&buf).map_err(|e| format!("{host}: {e}"))
}

/// What a 401 asked for (MCP authorization): where the server's protected resource metadata is, and the scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Challenge {
    pub resource_metadata: Option<String>,
    pub scope: Option<String>,
}

/// The `resource_metadata` and `scope` of a `WWW-Authenticate: Bearer ...` header.
pub fn parse_challenge(header: &str) -> Challenge {
    Challenge {
        resource_metadata: param(header, "resource_metadata"),
        scope: param(header, "scope"),
    }
}

/// The parameter `name` (any case) of a challenge's auth-params (RFC 9110 section 11.2: `name=token` or
/// `name="quoted string"`, comma separated). A quoted value is read whole, escapes and all, so text inside it is never a
/// parameter; an unterminated one ends the reading.
fn param(h: &str, name: &str) -> Option<String> {
    let mut s = h
        .trim_start()
        .split_once([' ', '\t'])
        .map_or("", |(_, r)| r);
    loop {
        s = s.trim_start_matches([' ', '\t', ',']);
        let (k, rest) = s.split_once('=')?;
        // A scheme of a second challenge comes before its first name.
        let k = k
            .trim_end()
            .rsplit([' ', '\t', ','])
            .next()
            .unwrap_or_default();
        let rest = rest.trim_start();
        let v = if let Some(q) = rest.strip_prefix('"') {
            let (mut v, mut it) = (String::new(), q.char_indices());
            let end = loop {
                match it.next()? {
                    (_, '\\') => v.extend(it.next().map(|(_, c)| c)),
                    (i, '"') => break i + 1,
                    (_, c) => v.push(c),
                }
            };
            s = &q[end..];
            v
        } else {
            let end = rest.find([',', ' ', '\t']).unwrap_or(rest.len());
            s = &rest[end..];
            rest[..end].to_string()
        };
        if k.eq_ignore_ascii_case(name) {
            return Some(v).filter(|v| !v.is_empty());
        }
    }
}

/// What [`Bridge::send`] fails with on a 402 and a 429, so a caller can answer either in its own words.
pub const PAYMENT_REQUIRED: &str = "the server answered HTTP 402";
pub const TOO_MANY_REQUESTS: &str = "the server answered HTTP 429";

/// One connector's HTTP session: the client, its headers, the server's session id and its last 401 challenge.
pub struct Bridge {
    client: reqwest::Client,
    url: reqwest::Url,
    headers: Mutex<HeaderMap>,
    sent: Mutex<std::collections::VecDeque<String>>,
    session: Mutex<Option<String>>,
    challenge: Mutex<Option<Challenge>>,
}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Bridge {{ url: {}, headers: <{} hidden> }}",
            self.at(),
            lock(&self.headers).len()
        )
    }
}

impl Bridge {
    /// A bridge to `url` sending `headers` (name, value) with every request.
    pub fn new(url: &str, headers: &[(String, String)], timeout: Duration) -> Result<Self, String> {
        install_crypto();
        let url = url_allowed(url)?;
        let h = Mutex::new(header_map(headers)?);
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none());
        // Plain HTTP passed url_allowed only for loopback. Never forward it through a proxy.
        let client = if url.scheme() == "http" {
            client.no_proxy()
        } else {
            client
        }
        .build()
        .map_err(|e| e.to_string())?;
        Ok(Self {
            client,
            url,
            headers: h,
            sent: Mutex::default(),
            session: Mutex::new(None),
            challenge: Mutex::new(None),
        })
    }

    /// Sends `headers` from now on (a new sign-in token) and forgets the last 401, keeping the server's session.
    pub fn set_headers(&self, headers: &[(String, String)]) -> Result<(), String> {
        *lock(&self.headers) = header_map(headers)?;
        *lock(&self.challenge) = None;
        Ok(())
    }

    /// Whether `headers` are the ones this bridge sends now.
    pub fn sends(&self, headers: &[(String, String)]) -> bool {
        header_map(headers).is_ok_and(|h| h == *lock(&self.headers))
    }

    /// Every header value this bridge sent or sends now: what a reply that echoes one must have scrubbed.
    pub fn secrets(&self) -> Vec<String> {
        let mut all: std::collections::BTreeSet<String> =
            lock(&self.sent).iter().cloned().collect();
        all.extend(values(&lock(&self.headers)));
        all.into_iter().collect()
    }

    /// The session id the server handed out, if any.
    pub fn session(&self) -> Option<String> {
        lock(&self.session).clone()
    }

    /// What the last answer asked for when it was a 401: where its sign-in starts (`seq_accounts::oauth::mcp::start`).
    /// Any other outcome (an answer, another status, no answer) forgets it, so a later failure is never read as a 401.
    pub fn challenge(&self) -> Option<Challenge> {
        lock(&self.challenge).clone()
    }

    /// Send one JSON-RPC message (or batch); returns the messages the server answered with (empty for 202).
    pub async fn send(&self, msg: &Value) -> Result<Vec<Value>, String> {
        let headers = lock(&self.headers).clone();
        remember(&mut lock(&self.sent), values(&headers));
        let mut secrets: Vec<_> = values(&headers).collect();
        let mut replies = self.request(msg, headers).await?;
        if !replies.is_empty() {
            // Include this request even if other calls have since rotated it out of the history.
            secrets.extend(self.secrets());
            let bare: Vec<_> = secrets
                .iter()
                .filter_map(|s| s.split_once(' ').map(|(_, v)| v.trim().to_owned()))
                .collect();
            secrets.extend(bare);
            secrets.extend(
                sequence_core::connectors::Spec {
                    url: self.url.to_string(),
                    ..Default::default()
                }
                .values(),
            );
            sequence_core::connectors::scrub_output(&mut replies, &secrets);
        }
        Ok(replies)
    }

    async fn request(&self, msg: &Value, headers: HeaderMap) -> Result<Vec<Value>, String> {
        let want = msg
            .get("id")
            .filter(|_| msg.get("method").is_some())
            .cloned();
        let mut req = self
            .client
            .post(self.url.clone())
            .headers(headers)
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .header("mcp-protocol-version", PROTOCOL_VERSION)
            .body(msg.to_string());
        if let Some(s) = self.session() {
            req = req.header(SESSION, s);
        }
        let resp = req.send().await.map_err(|e| {
            *lock(&self.challenge) = None;
            eprintln!("{}", self.diagnostic(&e));
            words(no_answer(&e, e.is_timeout()), &self.at())
        })?;
        if let Some(s) = resp.headers().get(SESSION).and_then(|v| v.to_str().ok()) {
            *lock(&self.session) = Some(s.to_string());
        }
        let status = resp.status();
        if status != reqwest::StatusCode::UNAUTHORIZED {
            *lock(&self.challenge) = None;
        }
        if status == reqwest::StatusCode::ACCEPTED {
            return Ok(vec![]);
        }
        if status == reqwest::StatusCode::NOT_FOUND && self.session().is_some() {
            *lock(&self.session) = None;
            return Err("the server ended the session (404); start the connector again".into());
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            let h = resp.headers().get(reqwest::header::WWW_AUTHENTICATE);
            let h = h.and_then(|v| v.to_str().ok()).unwrap_or_default();
            *lock(&self.challenge) = Some(parse_challenge(h));
            return Err("the server wants a sign-in (HTTP 401)".into());
        }
        if status.is_server_error() {
            let at = self.at();
            return Err(format!(
                "{at} had a problem on its side (HTTP {})",
                status.as_u16()
            ));
        }
        match status {
            reqwest::StatusCode::PAYMENT_REQUIRED => return Err(PAYMENT_REQUIRED.into()),
            reqwest::StatusCode::TOO_MANY_REQUESTS => return Err(TOO_MANY_REQUESTS.into()),
            _ => {}
        }
        if !status.is_success() {
            return Err(format!("the server answered HTTP {}", status.as_u16()));
        }
        let sse = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|c| c.starts_with("text/event-stream"));
        let mut body = resp.bytes_stream();
        if !sse {
            let mut buf = Vec::new();
            while let Some(chunk) = body.next().await {
                let chunk = chunk.map_err(|e| without_url(&e))?;
                if buf.len() + chunk.len() > MAX_BODY {
                    return Err("the server's reply is too big".into());
                }
                buf.extend_from_slice(&chunk);
            }
            if buf.iter().all(|b| b.is_ascii_whitespace()) {
                return Ok(vec![]);
            }
            let v: Value = crate::json_from_slice(&buf)
                .map_err(|e| format!("the server's reply is not JSON: {e}"))?;
            return Ok(match v {
                Value::Array(a) => a,
                v => vec![v],
            });
        }
        let mut out = vec![];
        let mut parser = SseParser::default();
        let mut read = 0usize;
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|e| without_url(&e))?;
            read += chunk.len();
            if read > MAX_BODY {
                return Err("the server's event stream is too big".into());
            }
            let mut done = false;
            for data in parser.push(&chunk) {
                let Ok(v) = crate::json_from_str::<Value>(&data) else {
                    continue;
                };
                if want.as_ref().is_some_and(|id| is_reply_to(&v, id)) {
                    done = true;
                }
                out.push(v);
            }
            if done {
                break;
            }
        }
        for data in parser.finish() {
            if let Ok(v) = crate::json_from_str::<Value>(&data) {
                out.push(v);
            }
        }
        Ok(out)
    }
}

/// How many header values a bridge remembers having sent: the newest, so what every reply is scrubbed against stays
/// small however often its token is renewed.
const SENT_KEPT: usize = 32;

/// Adds the values sent now to `sent`, each once and as the newest, and keeps the newest [`SENT_KEPT`].
fn remember(sent: &mut std::collections::VecDeque<String>, now: impl Iterator<Item = String>) {
    for v in now {
        sent.retain(|s| *s != v);
        sent.push_back(v);
    }
    let over = sent.len().saturating_sub(SENT_KEPT);
    sent.drain(..over);
}

fn values(h: &HeaderMap) -> impl Iterator<Item = String> + '_ {
    h.values().filter_map(|v| v.to_str().ok()).map(String::from)
}

fn header_map(headers: &[(String, String)]) -> Result<HeaderMap, String> {
    let mut h = HeaderMap::new();
    for (k, v) in headers {
        let name = HeaderName::from_bytes(k.as_bytes())
            .map_err(|_| format!("{k} is not a header name"))?;
        let mut val = HeaderValue::from_str(v)
            .map_err(|_| format!("the value of {k} is not a header value"))?;
        val.set_sensitive(true);
        h.insert(name, val);
    }
    Ok(h)
}

fn is_reply_to(v: &Value, id: &Value) -> bool {
    v.get("method").is_none() && v.get("id") == Some(id)
}

/// A reqwest error without the URL (a URL can carry a token in its query).
impl Bridge {
    /// What stderr keeps of a request that got no answer.
    fn diagnostic(&self, e: &reqwest::Error) -> String {
        format!("connector at {}: {}", self.at(), raw(e))
    }

    /// The server's address as a person reads it: its scheme and host. Never its port, user, path or query, which
    /// stay in the credential store with the rest of how it starts.
    fn at(&self) -> String {
        match self.url.host_str() {
            Some(h) => format!("{}://{h}", self.url.scheme()),
            None => "the server".into(),
        }
    }
}

/// Why a request got no answer, read off its error chain.
#[derive(Debug, PartialEq)]
enum NoAnswer {
    /// Nothing listens at the address.
    Refused,
    /// It took longer than the bridge waits.
    Slow,
    /// No resolver knows the name.
    NotFound,
    /// The secure connection (TLS) failed.
    Secure,
    /// It took the request and hung up.
    HungUp,
    Other,
}

/// The first cause in `e`'s chain that says why there was no answer; `slow` when the request ran out of time.
fn no_answer(e: &(dyn std::error::Error + 'static), slow: bool) -> NoAnswer {
    use std::io::ErrorKind as K;
    if slow {
        return NoAnswer::Slow;
    }
    let mut at = Some(e);
    while let Some(err) = at {
        let io = err.downcast_ref::<std::io::Error>();
        let kind = io.map(|i| i.kind());
        let tls = err.is::<rustls::Error>();
        let text = err.to_string();
        let why = match kind {
            Some(K::ConnectionRefused) => Some(NoAnswer::Refused),
            Some(K::TimedOut) => Some(NoAnswer::Slow),
            _ if text.contains("dns error") => Some(NoAnswer::NotFound),
            _ if tls || text.contains("certificate") => Some(NoAnswer::Secure),
            Some(K::ConnectionReset | K::ConnectionAborted | K::UnexpectedEof) => {
                Some(NoAnswer::HungUp)
            }
            _ if text.contains("connection closed before message completed") => {
                Some(NoAnswer::HungUp)
            }
            _ => None,
        };
        if let Some(why) = why {
            return why;
        }
        // An I/O error's source skips the error it wraps (the TLS error, in an I/O error, in another), so step into it.
        let inner = io
            .and_then(|i| i.get_ref())
            .map(|i| i as &(dyn std::error::Error + 'static));
        at = inner.or_else(|| err.source());
    }
    NoAnswer::Other
}

/// `why` in plain words naming the address `at`.
fn words(why: NoAnswer, at: &str) -> String {
    match why {
        NoAnswer::Refused => format!("nothing answered at {at}"),
        NoAnswer::Slow => format!("{at} took too long to answer"),
        NoAnswer::NotFound => format!("could not find {at}"),
        NoAnswer::Secure => format!("the secure connection to {at} failed"),
        NoAnswer::HungUp => format!("{at} closed the connection without answering"),
        NoAnswer::Other => format!("could not reach {at}"),
    }
}

/// `e` and every cause under it, without the URL: what the log keeps of a request that got no answer.
fn raw(e: &reqwest::Error) -> String {
    let mut s = e.to_string();
    let mut at = std::error::Error::source(e);
    while let Some(cause) = at {
        s.push_str(": ");
        s.push_str(&cause.to_string());
        at = cause.source();
    }
    // Any cause can repeat the address: none of it but the host stays.
    if let Some(u) = e.url() {
        s = s.replace(u.as_str(), "<connector url>");
        if let (Some(h), Some(p)) = (u.host_str(), u.port()) {
            s = s.replace(&format!("{h}:{p}"), h);
        }
    }
    s
}

fn without_url(e: &reqwest::Error) -> String {
    let mut s = e.to_string();
    if let Some(u) = e.url() {
        s = s.replace(u.as_str(), "<connector url>");
    }
    s
}

/// Server-sent events: the `data:` lines of each event, joined with newlines.
#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
    data: Vec<String>,
}

impl SseParser {
    /// Feed bytes; returns the data of every event that ended in them.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(bytes);
        let mut out = vec![];
        while let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    out.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(d) = line.strip_prefix("data:") {
                self.data.push(d.strip_prefix(' ').unwrap_or(d).to_string());
            }
        }
        out
    }
    /// The last event when the stream ended without a blank line.
    pub fn finish(&mut self) -> Vec<String> {
        let mut out = self.push(b"\n");
        if !self.data.is_empty() {
            out.push(self.data.join("\n"));
            self.data.clear();
        }
        out
    }
}

/// Ask an HTTP server for its tools (the Settings tool count): `initialize`, `notifications/initialized`, then every
/// page of `tools/list`.
pub async fn list_tools(
    url: &str,
    headers: &[(String, String)],
    timeout: Duration,
) -> Result<Vec<(String, bool)>, String> {
    Bridge::new(url, headers, timeout)?.tools().await
}

impl Bridge {
    /// [`list_tools`] on this bridge: each tool with whether it hints read-only (only a JSON `true` does). After a 401,
    /// [`Bridge::challenge`] says where the sign-in starts.
    pub async fn tools(&self) -> Result<Vec<(String, bool)>, String> {
        let b = self;
        let reply = |msgs: Vec<Value>, id: u64| -> Result<Value, String> {
            let v = msgs
                .into_iter()
                .find(|m| is_reply_to(m, &json!(id)))
                .ok_or("The server did not answer.")?;
            if let Some(e) = v.get("error") {
                return Err(format!(
                    "The server refused: {}",
                    e["message"].as_str().unwrap_or("error")
                ));
            }
            Ok(v["result"].clone())
        };
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":PROTOCOL_VERSION,"capabilities":{},"clientInfo":{"name":"sequence","version":"1"}}});
        reply(b.send(&init).await?, 1)?;
        b.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
            .await?;
        let mut tools = vec![];
        let mut cursor: Option<String> = None;
        for page in 0..20u64 {
            let id = 2 + page;
            let mut params = json!({});
            if let Some(c) = &cursor {
                params["cursor"] = json!(c);
            }
            let r = reply(
                b.send(&json!({"jsonrpc":"2.0","id":id,"method":"tools/list","params":params}))
                    .await?,
                id,
            )?;
            for t in r["tools"].as_array().into_iter().flatten() {
                if let Some(n) = t["name"].as_str() {
                    let ro = t["annotations"]["readOnlyHint"] == Value::Bool(true);
                    tools.push((n.to_string(), ro));
                }
            }
            cursor = r["nextCursor"].as_str().map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        Ok(tools)
    }
}

/// The bridges of the running connectors, one per wrapper process (`key`: what `seqd connector-run` sends, its
/// connector id and a per-process token), so each wrapper keeps its own MCP session. Its lock is never held while a
/// bridge is made: `make` reads the store (the lock a Remove holds while it calls [`Bridges::forget`]), so the one lock
/// order is the store's, then this one.
#[derive(Default)]
pub struct Bridges(Mutex<Made>);

#[derive(Default)]
struct Made {
    by_key: std::collections::HashMap<String, std::sync::Arc<Bridge>>,
    /// How many [`Bridges::forget`]s ran: a bridge made across one is made again, never kept.
    forgets: u64,
}

impl Bridges {
    /// The bridge for `key`, made with `make` the first time, outside this lock. A forget while it was made (a Remove)
    /// makes it again, so `make` checks again that its connector is still there; a bridge made by another caller
    /// meanwhile is the one given.
    pub fn get_or_make(
        &self,
        key: &str,
        make: impl Fn() -> Result<Bridge, String>,
    ) -> Result<std::sync::Arc<Bridge>, String> {
        for _ in 0..8 {
            let seen = {
                let m = lock(&self.0);
                if let Some(b) = m.by_key.get(key) {
                    return Ok(b.clone());
                }
                m.forgets
            };
            let b = std::sync::Arc::new(make()?);
            let mut m = lock(&self.0);
            if m.forgets != seen {
                continue;
            }
            if let Some(first) = m.by_key.get(key) {
                return Ok(first.clone());
            }
            if m.by_key.len() >= 256 {
                m.by_key.clear();
            }
            m.by_key.insert(key.to_string(), b.clone());
            return Ok(b);
        }
        Err("the connector changed while its session started; try again".into())
    }
    /// Drops every bridge whose key starts with `prefix` (a removed connector's).
    pub fn forget(&self, prefix: &str) {
        let mut m = lock(&self.0);
        m.forgets += 1;
        m.by_key.retain(|k, _| !k.starts_with(prefix));
    }
    /// The live bridges whose key starts with `prefix` (a connector's at one address, to give a new token to).
    pub fn with_prefix(&self, prefix: &str) -> Vec<std::sync::Arc<Bridge>> {
        let m = lock(&self.0);
        let at = m.by_key.iter().filter(|(k, _)| k.starts_with(prefix));
        at.map(|(_, b)| b.clone()).collect()
    }
    pub fn len(&self) -> usize {
        lock(&self.0).by_key.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An error and what caused it, as the HTTP stack chains them.
    #[derive(Debug)]
    struct Chained(&'static str, Option<std::io::Error>);

    impl std::fmt::Display for Chained {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for Chained {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            self.1.as_ref().map(|e| e as _)
        }
    }

    /// What a request that got no answer says, on stderr and to the person, and how a bridge prints itself, name the
    /// address by its scheme and host only: never its port, path or query.
    #[tokio::test]
    async fn an_unanswered_request_names_only_the_scheme_and_host() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let url = format!("http://127.0.0.1:{port}/planted-path?token=planted-token-13");
        let b = Bridge::new(&url, &[], Duration::from_secs(5)).unwrap();
        let said = b
            .send(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}))
            .await
            .unwrap_err();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let e = client.get(&url).send().await.unwrap_err();
        for text in [said, b.diagnostic(&e), format!("{b:?}")] {
            assert!(text.contains("http://127.0.0.1"), "{text}");
            assert!(!text.contains(&format!(":{port}")), "{text}");
            assert!(!text.contains("planted"), "{text}");
        }
    }

    /// A name no resolver knows reads as not found (the tests reach no network, so the chain is built here the way
    /// the connector of the HTTP stack builds it: "dns error" over the resolver's own error).
    #[test]
    fn a_name_that_does_not_resolve_reads_as_not_found() {
        let lookup = std::io::Error::other("failed to lookup address information");
        let dns = Chained("client error (Connect)", None);
        let e = Chained("dns error", Some(lookup));
        assert_eq!(no_answer(&e, false), NoAnswer::NotFound);
        assert_eq!(
            no_answer(&dns, false),
            NoAnswer::Other,
            "control: a connect error without the resolver's mark is not read as one"
        );
        assert_eq!(
            words(NoAnswer::NotFound, "mcp.example.test"),
            "could not find mcp.example.test"
        );
        assert_eq!(
            words(NoAnswer::Other, "mcp.example.test"),
            "could not reach mcp.example.test"
        );
    }
}
