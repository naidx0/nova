//! Browser sign-in for a provider that offers one to an app like Nova: OAuth 2.0 for native apps (RFC 8252) with a
//! loopback redirect and PKCE S256 (RFC 7636). [`start`] binds 127.0.0.1 on a free port and builds the provider's
//! authorize URL; the app opens it; [`finish`] waits for the one GET the browser makes back, checks `state`, exchanges
//! the code at the provider's token endpoint ([`TokenExchange`], so tests inject a fake), keeps the result through the
//! `keep` the caller gives ([`finish`]'s last argument; the credential path is the OS credential store) and answers the
//! browser with one plain
//! page. Nothing here writes the token to a file or a log, and [`Pending`]'s Debug leaves the verifier out.
//!
//! [`OAUTH`] is the one table of providers. A provider without a loopback client Nova may use is `Unsupported`, with
//! the reason; its Connect keeps the CLI's own login or a pasted key. An HTTP connector's sign-in, MCP authorization
//! on the same listener, is [`mcp`]; Gmail and Calendar's Google sign-in, at Google's fixed endpoints, is [`google`].
pub mod google;
pub mod mcp;

use crate::{Account, Accounts, Error, Result};
use base64::Engine;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where a supported provider's browser sign-in goes, and what the result is kept as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoints {
    /// The page the browser opens (the provider's authorize endpoint).
    pub authorize: &'static str,
    /// Where the code is exchanged (a JSON POST with the code and the PKCE verifier).
    pub token: &'static str,
    /// The result is an API key for this OpenAI-compatible base URL, kept as a custom provider's key.
    pub base_url: &'static str,
}

/// Whether a provider has a browser sign-in Nova can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Loopback(Endpoints),
    /// Why not, in one line: Connect keeps the CLI's own login or a pasted key.
    Unsupported(&'static str),
}

/// One provider in [`OAUTH`]: its id as the accounts store names it, the name people know, and its support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OAuthRow {
    pub provider: &'static str,
    pub name: &'static str,
    pub support: Support,
}

/// Every provider's browser sign-in. Only documented public endpoints that accept a loopback redirect from any app.
pub const OAUTH: &[OAuthRow] = &[
    OAuthRow {
        provider: "claude",
        name: "Anthropic",
        support: Support::Unsupported(
            "Anthropic has no browser sign-in for other apps; its plan sign-in belongs to Claude Code",
        ),
    },
    OAuthRow {
        provider: "codex",
        name: "OpenAI",
        support: Support::Unsupported(
            "OpenAI has no browser sign-in for other apps; its ChatGPT sign-in belongs to Codex",
        ),
    },
    OAuthRow {
        provider: "gemini",
        name: "Google",
        support: Support::Unsupported(
            "Google's sign-in needs an OAuth client registered to Nova, and Nova has none yet",
        ),
    },
    OAuthRow {
        provider: "grok",
        name: "xAI",
        support: Support::Unsupported("xAI's API takes keys only"),
    },
    // OpenRouter's documented PKCE flow (openrouter.ai/docs, "OAuth PKCE"): any app, any localhost callback, and the
    // exchange returns a key the person can revoke in their OpenRouter settings.
    OAuthRow {
        provider: "custom_openrouter",
        name: "OpenRouter",
        support: Support::Loopback(Endpoints {
            authorize: "https://openrouter.ai/auth",
            token: "https://openrouter.ai/api/v1/auth/keys",
            base_url: "https://openrouter.ai/api/v1",
        }),
    },
];

/// The provider's row in [`OAUTH`].
pub fn row(provider: &str) -> Option<&'static OAuthRow> {
    OAUTH.iter().find(|r| r.provider == provider)
}

/// Whether Connect offers "Sign in with browser" for this provider.
pub fn supported(provider: &str) -> bool {
    matches!(row(provider).map(|r| r.support), Some(Support::Loopback(_)))
}

/// A browser sign-in that has started: the URL to open, the `state` the browser must bring back, and the bound port.
pub struct Pending {
    pub provider: String,
    pub auth_url: String,
    pub state: String,
    pub listener_port: u16,
    verifier: String,
    listener: TcpListener,
    cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending")
            .field("provider", &self.provider)
            .field("auth_url", &self.auth_url)
            .field("state", &self.state)
            .field("listener_port", &self.listener_port)
            .finish_non_exhaustive()
    }
}

impl Pending {
    /// Setting it to true makes [`finish`] stop waiting ("Cancel" beside "Waiting for the browser").
    pub fn canceller(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    /// Where the browser comes back to.
    pub fn redirect(&self) -> String {
        redirect(self.listener_port, &self.state)
    }
}

fn redirect(port: u16, state: &str) -> String {
    format!("http://localhost:{port}/callback/{state}")
}

/// Exchanges the code at the provider's token endpoint. The real one is [`CurlExchange`]; tests pass a fake.
pub trait TokenExchange: Send + Sync {
    /// POSTs `body` as JSON to `url` and returns the response body, or one line on what failed.
    fn post_json(&self, url: &str, body: &serde_json::Value)
        -> std::result::Result<String, String>;
}

/// The system's curl (Windows 10 and later, macOS and Linux ship it): the body goes on stdin, never on the command line.
/// It is also the MCP sign-in's [`mcp::Fetch`].
pub struct CurlExchange;

/// The most a sign-in answer may be (`--max-filesize`, and checked here: older curls skip it without a length).
const MAX_ANSWER: usize = 65536;

/// A debug profile's fake token endpoint: `<profile>/debug-curl` ([`curl_program`]).
pub const DEBUG_CURL: &str = "debug-curl";

/// What curl keeps of the environment, which is cleared (#1051: never the run's `SEQ_RUN_TOKEN` or another secret): the
/// proxy and CA variables, so a person behind a proxy or with their own CA can still sign in, and Windows' `SystemRoot`.
const CURL_ENV: [&str; 12] = [
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "SystemRoot",
];

/// Where the system's curl may be outside Windows, in this order (#1051): NixOS has no `/usr/bin/curl`, only its system
/// profile's. Never PATH.
pub const CURL_DIRS: [&str; 3] = ["/usr/bin", "/run/current-system/sw/bin", "/bin"];

/// What a sign-in or a key check says when none of the system paths holds a curl: it fails closed, never trying PATH.
pub const NO_CURL: &str = "curl not found at the system paths";

/// The first of `dirs` that holds a curl file (`curl.exe` on Windows), in order. The product passes the fixed system
/// folders ([`curl_program`]); a test passes stand-ins.
pub fn curl_in(dirs: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) { "curl.exe" } else { "curl" };
    dirs.iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// The curl a sign-in runs (#1051): the system's by absolute path ([`CURL_DIRS`], or `%SystemRoot%\System32` on
/// Windows), never a `curl` found on PATH, where a planted one would get the refresh token and client secret; none there
/// is `None`. A debug run (`backend` is a debug profile's) runs the profile's [`DEBUG_CURL`] when there is one, the
/// tests' fake endpoint: whoever can write there can read that profile's test-only secrets anyway, and a debug run never
/// reaches the OS store.
pub fn curl_program(backend: &seq_vault::Backend) -> Option<std::path::PathBuf> {
    if let seq_vault::Backend::Profile(vault) = backend {
        let fake = vault.parent().unwrap_or(vault).join(DEBUG_CURL);
        if fake.is_file() {
            return Some(fake);
        }
    }
    system_curl()
}

/// The system's curl by absolute path ([`CURL_DIRS`], or `%SystemRoot%\System32` on Windows), never PATH; `None` when
/// none is there. Every call to GitHub runs this one too.
pub fn system_curl() -> Option<std::path::PathBuf> {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from);
        let root = root
            .filter(|r| r.is_absolute())
            .unwrap_or(r"C:\Windows".into());
        return curl_in(&[root.join("System32")]);
    }
    curl_in(&CURL_DIRS.map(Into::into))
}

/// [`curl_program`] for this process's secret store, its environment cleared but for [`CURL_ENV`], with no console
/// window: what a sign-in and seqd's key check run (#1051). curl writes the TLS session keys to `SSLKEYLOGFILE` when it
/// is set (anyone with it could read the exchange); that, the run's `SEQ_RUN_TOKEN` and the rest never reach it.
pub fn curl_command() -> std::result::Result<std::process::Command, &'static str> {
    let mut c = std::process::Command::new(curl_program(&seq_vault::backend()).ok_or(NO_CURL)?);
    sequence_core::process::hide_console(&mut c);
    c.env_clear().envs(
        CURL_ENV
            .iter()
            .filter_map(|k| std::env::var_os(k).map(|v| (k, v))),
    );
    Ok(c)
}

impl CurlExchange {
    /// Runs curl on `url` with `body` on stdin: https only, no redirect followed, no URL globbing, no `~/.curlrc`, no
    /// `SSLKEYLOGFILE`, 30 s, an answer of at most 64 KiB. A failure is one line of ours: neither the answer nor curl's
    /// stderr is quoted. Only exit 22 (`--fail`) with HTTP 400 or 401 is [`mcp::Failed::Status`], the server's refusal:
    /// curl exits 22 for every status from 400 up, and for a proxy's refusal of the tunnel (status 000) too.
    fn run(
        &self,
        url: &str,
        body: Option<(&str, &str)>,
    ) -> std::result::Result<String, mcp::Failed> {
        use mcp::Failed::{Other, Status};
        use std::process::Stdio;
        let mut c = curl_command().map_err(|e| Other(e.into()))?;
        // `-q` only works first: it keeps a ~/.curlrc (`-L`, `-k`, a trace file) out of the call.
        c.args([
            "-q",
            "-s",
            "--fail",
            "--proto",
            "=https",
            "--globoff",
            "--tlsv1.2",
        ])
        .args(["--max-time", "30", "--max-filesize", "65536"])
        // The HTTP status as the answer's last line (printed with `--fail` too), so a refusal is told from a 429 or a 503.
        .args(["-w", "\n%{http_code}"])
        // Every caller reads JSON; github.com's OAuth endpoints (the GitHub App sign-in) answer form-encoded otherwise.
        .args(["-H", "Accept: application/json"]);
        if let Some((kind, _)) = body {
            c.args([
                "-H",
                &format!("Content-Type: {kind}"),
                "--data-binary",
                "@-",
            ]);
        }
        c.args(["--url", url])
            .stdin(if body.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c
            .spawn()
            .map_err(|e| Other(format!("could not start curl: {e}")))?;
        let sent = match (child.stdin.take(), body) {
            (Some(mut i), Some((_, b))) => i.write_all(b.as_bytes()).is_ok(),
            _ => true,
        };
        // The answer, then `\n` and the three digits of the status.
        let limit = MAX_ANSWER + 4;
        let mut out = Vec::new();
        if let Some(o) = child.stdout.take() {
            let _ = o.take(limit as u64 + 1).read_to_end(&mut out);
        }
        if out.len() > limit {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|e| Other(format!("curl: {e}")))?;
        let over = || Other("the answer is over 64 KiB; refused".into());
        if out.len() > limit {
            return Err(over());
        }
        let cut = out.iter().rposition(|&b| b == b'\n');
        let no = cut.is_some_and(|i| matches!(&out[i + 1..], b"400" | b"401"));
        // No redirect is followed (no `-L`), and none is read either: a 3xx's body is not the document asked for.
        if cut.is_some_and(|i| out[i + 1..].starts_with(b"3")) {
            return Err(Other(
                "the server answered a redirect, which is not followed".into(),
            ));
        }
        out.truncate(cut.unwrap_or(0));
        if out.len() > MAX_ANSWER {
            return Err(over());
        }
        if !status.success() || !sent || cut.is_none() {
            let code = status.code().map_or("none".into(), |c| c.to_string());
            let line = format!("the request failed (curl exit {code})");
            let refused = code == "22" && no;
            return Err(if refused { Status(line) } else { Other(line) });
        }
        String::from_utf8(out).map_err(|_| Other("the answer is not text".into()))
    }
}

impl TokenExchange for CurlExchange {
    fn post_json(
        &self,
        url: &str,
        body: &serde_json::Value,
    ) -> std::result::Result<String, String> {
        let body = body.to_string();
        self.run(url, Some(("application/json", &body)))
            .map_err(|e| format!("the token exchange failed: {e}"))
    }
}

impl mcp::Fetch for CurlExchange {
    fn get_url(&self, url: &str) -> std::result::Result<String, mcp::Failed> {
        self.run(url, None)
    }
    fn post_form(&self, url: &str, form: &str) -> std::result::Result<String, mcp::Failed> {
        self.run(url, Some(("application/x-www-form-urlencoded", form)))
    }
    fn post_json(&self, url: &str, body: &str) -> std::result::Result<String, mcp::Failed> {
        self.run(url, Some(("application/json", body)))
    }
}

fn random_b64(n: usize) -> Result<String> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).map_err(|e| Error::Invalid(format!("no random source: {e}")))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
}

/// The PKCE S256 challenge for `verifier`.
pub fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let hex = |c: u8| (c as char).to_digit(16);
                match (hex(b[i + 1]), hex(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        o.push((h * 16 + l) as u8);
                        i += 3;
                        continue;
                    }
                    _ => o.push(b'%'),
                }
            }
            b'+' => o.push(b' '),
            c => o.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

/// Starts a browser sign-in for `provider`: binds 127.0.0.1 on a free port and builds the authorize URL with the PKCE
/// challenge, the `state` and the loopback redirect. An unsupported provider is refused with its reason.
pub fn start(provider: &str) -> Result<Pending> {
    let r = row(provider).ok_or_else(|| Error::Provider(provider.into()))?;
    let ep = match r.support {
        Support::Loopback(ep) => ep,
        Support::Unsupported(why) => return Err(Error::Invalid(why.into())),
    };
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let state = random_b64(24)?;
    let verifier = random_b64(48)?;
    let auth_url = format!(
        "{}?callback_url={}&code_challenge={}&code_challenge_method=S256&state={}",
        ep.authorize,
        encode(&redirect(port, &state)),
        challenge(&verifier),
        encode(&state),
    );
    Ok(Pending {
        provider: provider.into(),
        auth_url,
        state,
        listener_port: port,
        verifier,
        listener,
        cancel: Arc::default(),
    })
}

/// A Unicode format character (general category Cf, Unicode 15.1): bidi overrides, marks and isolates, zero-width
/// characters, the soft hyphen, and the rest of the class. They draw nothing, or turn the text around them.
fn format_char(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{890}'..='\u{891}' | '\u{8e2}'
        | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{110bd}' | '\u{110cd}'
        | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}')
}

/// The browser's one request back: its path's state (or `state=`), and `code` or `error`.
struct Callback {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
    /// RFC 9207: the issuer that answered, when the server names it.
    iss: Option<String>,
}

fn parse_target(target: &str) -> Option<Callback> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let rest = path.strip_prefix("/callback")?;
    let mut cb = Callback {
        state: rest.strip_prefix('/').filter(|s| !s.is_empty()).map(decode),
        code: None,
        error: None,
        iss: None,
    };
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => cb.code = Some(decode(v)),
            "error" => cb.error = Some(decode(v)),
            "iss" => cb.iss = Some(decode(v)),
            "state" if cb.state.is_none() => cb.state = Some(decode(v)),
            _ => {}
        }
    }
    Some(cb)
}

/// The request line's target, from at most 8 KiB of the request.
fn read_target(sock: &mut TcpStream) -> Option<String> {
    sock.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while buf.len() < 8192 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match sock.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let mut parts = text.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then_some(())?;
    parts.next().map(str::to_string)
}

/// The one plain page the browser shows.
pub const CLOSE_PAGE: &str = "You can close this tab.";

fn answer(sock: &mut TcpStream, status: &str, body: &str) {
    let page = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Nova</title><p style=\"font:16px system-ui;margin:48px\">{body}</p>"
    );
    let _ = write!(
        sock,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = sock.flush();
}

/// What [`finish`] does with the exchanged key: make the account from the provider's name, its base URL and the key
/// (the account's credential path is the OS credential store), and return it.
pub type Keep<'a> = dyn Fn(&Accounts, &str, &str, Option<&str>) -> Result<Account> + 'a;

/// Waits up to `timeout` for the browser's one GET back on `listener` (a stray path is answered 404 and waited past),
/// checks `state` and returns the socket to answer on with the code. A wrong state, an error from `who`, no code, a
/// cancel or the timeout are refused in one line, and the browser is told.
fn take_code(
    listener: &TcpListener,
    cancel: &AtomicBool,
    timeout: Duration,
    state: &str,
    who: &str,
) -> Result<(TcpStream, String, Option<String>)> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    let (mut sock, cb) = loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(Error::Invalid("sign-in cancelled".into()));
        }
        match listener.accept() {
            Ok((mut sock, _)) => {
                sock.set_nonblocking(false)?;
                match read_target(&mut sock).as_deref().and_then(parse_target) {
                    Some(cb) => break (sock, cb),
                    // A favicon or a stray request: not the sign-in, keep waiting.
                    None => answer(&mut sock, "404 Not Found", "Not found."),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    let took = match timeout.as_secs() {
                        0 => format!("{} ms", timeout.as_millis()),
                        s => format!("{s} s"),
                    };
                    return Err(Error::Invalid(format!(
                        "no answer from the browser in {took}; sign-in refused"
                    )));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e.into()),
        }
    };
    let s = &mut sock;
    if cb.state.as_deref() != Some(state) {
        answer(
            s,
            "400 Bad Request",
            "This sign-in was not started by Nova. You can close this tab.",
        );
        return Err(Error::Invalid(
            "the browser came back with a different state; sign-in refused".into(),
        ));
    }
    if let Some(err) = cb.error {
        answer(
            s,
            "200 OK",
            "Sign-in did not finish. You can close this tab.",
        );
        // The server's words, up to 8 KiB of anything: each control character a space, a quote and every format
        // character left out (they could close the quote or turn the text around), cut short, shown quoted.
        let plain: String = err
            .chars()
            .filter(|&c| c != '"' && !format_char(c))
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let words: String = plain.split_whitespace().collect::<Vec<_>>().join(" ");
        let words: String = words.chars().take(120).collect();
        return Err(Error::Invalid(format!("{who} said: \"{words}\"")));
    }
    let Some(code) = cb.code.filter(|c| !c.is_empty()) else {
        answer(
            s,
            "400 Bad Request",
            "Sign-in did not finish. You can close this tab.",
        );
        return Err(Error::Invalid(
            "the browser came back without a code".into(),
        ));
    };
    Ok((sock, code, cb.iss))
}

/// Waits up to `timeout` for the browser to come back to `pending`'s port, checks `state`, exchanges the code through
/// `exchange`, and keeps the result through `keep` (name, base URL and key; the account's credential path is the OS
/// credential store), returning the account it made. A wrong state, an error from the provider, a cancel or the
/// timeout are refused in one line.
pub fn finish(
    pending: Pending,
    timeout: Duration,
    exchange: &dyn TokenExchange,
    accounts: &Accounts,
    keep: &Keep<'_>,
) -> Result<Account> {
    let r = row(&pending.provider).ok_or_else(|| Error::Provider(pending.provider.clone()))?;
    let Support::Loopback(ep) = r.support else {
        return Err(Error::Provider(pending.provider.clone()));
    };
    let (mut sock, code, _) = take_code(
        &pending.listener,
        &pending.cancel,
        timeout,
        &pending.state,
        r.name,
    )?;
    let s = &mut sock;
    let body = serde_json::json!({
        "code": code,
        "code_verifier": pending.verifier,
        "code_challenge_method": "S256",
    });
    let key = exchange.post_json(ep.token, &body).and_then(|text| {
        crate::json_from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v["key"].as_str().map(str::to_string))
            .filter(|k| !k.is_empty())
            .ok_or_else(|| format!("{} sent no key back", r.name))
    });
    let key = match key {
        Ok(k) => k,
        Err(e) => {
            answer(
                s,
                "200 OK",
                "Sign-in did not finish. You can close this tab.",
            );
            return Err(Error::Invalid(e));
        }
    };
    match keep(accounts, r.name, ep.base_url, Some(&key)) {
        Ok(a) => {
            answer(s, "200 OK", CLOSE_PAGE);
            Ok(a)
        }
        Err(e) => {
            answer(
                s,
                "200 OK",
                "Sign-in did not finish. You can close this tab.",
            );
            Err(e)
        }
    }
}

/// The platform's opener for `url` (Windows' URL handler, macOS `open`, `xdg-open`), with no console window.
pub fn open_command(url: &str) -> std::process::Command {
    #[cfg(windows)]
    let mut c = {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut c = {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut c = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    sequence_core::process::hide_console(&mut c);
    c
}
