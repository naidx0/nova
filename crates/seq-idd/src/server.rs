//! The HTTP surface: one JSON document in, one out, `Connection: close` on every answer. Each connection is its
//! own task, so a slow caller holds only itself. Registry calls take turns on the one sqlite connection; a sign-in
//! that waits on a provider (GitHub, Google) waits outside that turn, and each client may start only so many of
//! those a minute, so nobody can stall the registry or spend the provider's limits for everyone.
use crate::github::{GitHubClaims, Poll};
use seq_id::{AttestPurpose, Attestation, Claims, Mailer, Registry, SqliteStore, Store};
use sequence_core::sync::Mutex;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::MutexGuard;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Requests are small JSON; anything bigger is not a sign-in.
const HEAD_MAX: usize = 16 * 1024;
const BODY_MAX: usize = 64 * 1024;
/// A request must arrive whole within this, and its answer be taken within it.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Connections served at once; one more is closed unanswered.
const MAX_CONNECTIONS: usize = 256;
/// Sign-ins that reach a provider: each client may start this many per window, and this many run at once.
const PROVIDER_CALLS: u32 = 20;
const PROVIDER_WINDOW: Duration = Duration::from_secs(60);
const PROVIDER_BUSY: usize = 8;

/// The registry over its sqlite file, how it mails codes, and the provider verifier for
/// `POST /v1/signin/google` (`None` until `--google-client-id` configures one).
pub struct App {
    pub reg: Registry<SqliteStore>,
    pub mailer: Box<dyn Mailer + Send>,
    pub github: Option<crate::github::GitHubClaims>,
    pub claims: Option<Box<dyn Claims + Send>>,
}

/// What the connection tasks share: the registry and its mailer behind one lock (sqlite is one connection), the
/// providers beside it.
struct Shared {
    reg: Mutex<(Registry<SqliteStore>, Box<dyn Mailer + Send>)>,
    github: Option<GitHubClaims>,
    claims: Option<Mutex<Box<dyn Claims + Send>>>,
    limit: Mutex<Limiter>,
    open: AtomicUsize,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Provider sign-ins started per client in the current window, and how many run now.
#[derive(Default)]
struct Limiter {
    calls: HashMap<IpAddr, (Instant, u32)>,
    busy: usize,
}

/// One provider sign-in in flight, counted against its client; dropping it frees its place.
struct Turn<'a>(&'a Mutex<Limiter>);

impl<'a> Turn<'a> {
    fn take(limit: &'a Mutex<Limiter>, who: IpAddr) -> Option<Turn<'a>> {
        let now = Instant::now();
        let mut l = locked(limit);
        if l.calls.len() > 4096 {
            l.calls
                .retain(|_, (since, _)| now.duration_since(*since) < PROVIDER_WINDOW);
        }
        let busy = l.busy;
        let (since, n) = l.calls.entry(who).or_insert((now, 0));
        if now.duration_since(*since) >= PROVIDER_WINDOW {
            (*since, *n) = (now, 0);
        }
        if *n >= PROVIDER_CALLS || busy >= PROVIDER_BUSY {
            return None;
        }
        *n += 1;
        l.busy += 1;
        Some(Turn(limit))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        locked(self.0).busy -= 1;
    }
}

/// The client a request comes from: its peer, or, behind a proxy on this host, the address the proxy appended last
/// to `X-Forwarded-For` (the entries before it are the client's own word).
fn client(peer: IpAddr, forwarded: Option<&str>) -> IpAddr {
    forwarded
        .filter(|_| peer.is_loopback())
        .and_then(|f| f.rsplit(',').next())
        .and_then(|last| last.trim().parse().ok())
        .unwrap_or(peer)
}

/// Answer requests until the listener errors.
pub async fn serve(l: TcpListener, app: App) -> std::io::Result<()> {
    let shared = Arc::new(Shared {
        reg: Mutex::new((app.reg, app.mailer)),
        github: app.github,
        claims: app.claims.map(Mutex::new),
        limit: Mutex::default(),
        open: AtomicUsize::new(0),
    });
    loop {
        let (mut c, peer) = l.accept().await?;
        if shared.open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            shared.open.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let shared = shared.clone();
        tokio::spawn(async move {
            let (code, body) = match tokio::time::timeout(READ_TIMEOUT, read_req(&mut c)).await {
                Ok(Ok(r)) => {
                    let who = client(peer.ip(), r.forwarded.as_deref());
                    let s = shared.clone();
                    tokio::task::spawn_blocking(move || s.route(who, &r))
                        .await
                        .unwrap_or_else(|_| (500, err("the call failed")))
                }
                Ok(Err(e)) => (400, err(&format!("the request is not HTTP: {e}"))),
                Err(_) => (408, err("the request did not arrive in time")),
            };
            let _ = tokio::time::timeout(READ_TIMEOUT, write_res(&mut c, code, &body)).await;
            shared.open.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

struct Req {
    method: String,
    path: String,
    auth: Option<String>,
    forwarded: Option<String>,
    body: Vec<u8>,
}

async fn read_req(c: &mut TcpStream) -> std::io::Result<Req> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= HEAD_MAX {
            return Err(std::io::Error::other("head too big"));
        }
        c.read_exact(&mut byte).await?;
        head.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.split("\r\n");
    let mut req = lines.next().unwrap_or_default().split_whitespace();
    let (method, path) = match (req.next(), req.next()) {
        (Some(m), Some(p)) => (m.to_string(), p.to_string()),
        _ => return Err(std::io::Error::other("no request line")),
    };
    let (mut auth, mut forwarded, mut len) = (None, None, 0usize);
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        match k.trim().to_ascii_lowercase().as_str() {
            "authorization" => auth = v.trim().strip_prefix("Bearer ").map(str::to_string),
            "x-forwarded-for" => forwarded = Some(v.trim().to_string()),
            "content-length" => len = v.trim().parse().unwrap_or(0),
            _ => {}
        }
    }
    if len > BODY_MAX {
        return Err(std::io::Error::other("body too big"));
    }
    let mut body = vec![0u8; len];
    c.read_exact(&mut body).await?;
    Ok(Req {
        method,
        path,
        auth,
        forwarded,
        body,
    })
}

async fn write_res(c: &mut TcpStream, code: u16, body: &str) -> std::io::Result<()> {
    let status = match code {
        200 => "200 OK",
        204 => "204 No Content",
        400 => "400 Bad Request",
        401 => "401 Unauthorized",
        404 => "404 Not Found",
        408 => "408 Request Timeout",
        429 => "429 Too Many Requests",
        _ => "500 Internal Server Error",
    };
    let body = if code == 204 { "" } else { body };
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    c.write_all(head.as_bytes()).await
}

fn err(msg: &str) -> String {
    serde_json::json!({"error": msg}).to_string()
}

#[derive(Deserialize)]
struct EmailReq {
    email: String,
}
#[derive(Deserialize)]
struct NonceReq {
    email: Option<String>,
    purpose: AttestPurpose,
}
#[derive(Deserialize)]
struct SigninReq {
    email: String,
    code: String,
    attestation: Option<Attestation>,
}
#[derive(Deserialize)]
struct GoogleReq {
    credential: String,
    attestation: Option<Attestation>,
}
#[derive(Deserialize)]
struct AttReq {
    attestation: Attestation,
}
#[derive(Deserialize)]
struct RevokeReq {
    key: String,
    /// The bound computer's fresh signature over the removal.
    attestation: Option<Attestation>,
}
#[derive(Deserialize)]
struct AdmitReq {
    attestation: Attestation,
    key: String,
    /// The signed device circle the admitting computer leaves for the machine (the account carries bytes).
    circle: Option<String>,
}

/// Every arm answers `Result<(status, body), (status, body)>`: bad calls and bad sessions are their own
/// status, a registry refusal is a 400 carrying its message.
type Answer = Result<(u16, String), (u16, String)>;

fn body_of<T: serde::de::DeserializeOwned>(b: &[u8]) -> Result<T, (u16, String)> {
    crate::json_from_slice(b).map_err(|_| (400, err("the body is not the JSON the call takes")))
}

fn token(auth: Option<&str>) -> Result<&str, (u16, String)> {
    auth.ok_or((401, err("sign in first")))
}

fn reg<T>(r: Result<T, String>) -> Result<T, (u16, String)> {
    r.map_err(|e| (400, err(&e)))
}

fn json(code: u16, v: serde_json::Value) -> Answer {
    Ok((code, v.to_string()))
}

/// A provider's email, already verified, for [`Registry::sign_in`].
struct Verified(String);

impl Claims for Verified {
    fn email_of(&self, _: &str) -> Result<String, String> {
        Ok(self.0.clone())
    }
}

impl Shared {
    fn route(&self, who: IpAddr, r: &Req) -> (u16, String) {
        let answer = match (r.method.as_str(), r.path.as_str()) {
            (
                "POST",
                "/v1/signin/github/device" | "/v1/signin/github/poll" | "/v1/signin/google",
            ) => self.provider(who, &r.path, &r.body),
            // The sign-ins set up here, which the app offers: email always (codes go through the mailer).
            ("GET", "/health") => {
                let auth = [
                    self.github.as_ref().map(|_| "github"),
                    // Google only with a client id: the app's button starts from `/v1/signin/google/client`.
                    (self.claims.as_ref()).and_then(|c| locked(c).client_id().map(|_| "google")),
                    Some("email"),
                ];
                json(
                    200,
                    serde_json::json!({"ok":true,"service":"seq-idd","auth":auth.iter().flatten().collect::<Vec<_>>()}),
                )
            }
            ("GET", "/v1/signin/google/client") => self
                .claims
                .as_ref()
                .and_then(|c| locked(c).client_id().map(str::to_string))
                .ok_or_else(|| (400, err("Google sign-in is not set up on this registry")))
                .and_then(|id| json(200, serde_json::json!({"client_id":id}))),
            _ => {
                let reg = locked(&self.reg);
                route(
                    &reg.0,
                    &*reg.1,
                    &r.method,
                    &r.path,
                    r.auth.as_deref(),
                    &r.body,
                )
            }
        };
        answer.unwrap_or_else(|(c, b)| (c, b))
    }

    /// A sign-in that asks GitHub or Google: the provider's answer is awaited outside the registry's turn, and
    /// each one counts against its client.
    fn provider(&self, who: IpAddr, path: &str, body: &[u8]) -> Answer {
        let not_set_up = |name: &str| {
            (
                400,
                err(&format!("{name} sign-in is not set up on this registry")),
            )
        };
        if path == "/v1/signin/google" {
            let claims = self.claims.as_ref().ok_or_else(|| not_set_up("Google"))?;
            let b = body_of::<GoogleReq>(body)?;
            let _turn = self.turn(who)?;
            let email = reg(locked(claims).email_of(&b.credential))?;
            return self.signed_in(email, b.attestation.as_ref());
        }
        let github = self.github.as_ref().ok_or_else(|| not_set_up("GitHub"))?;
        if path == "/v1/signin/github/device" {
            let _turn = self.turn(who)?;
            return json(200, reg(github.start())?);
        }
        #[derive(Deserialize)]
        struct PollReq {
            device_code: String,
        }
        let code = body_of::<PollReq>(body)?.device_code;
        let _turn = self.turn(who)?;
        match reg(github.poll(&code))? {
            Poll::Waiting(interval) => {
                json(200, serde_json::json!({"pending":true,"interval":interval}))
            }
            Poll::Authorized(access) => self.signed_in(reg(github.email_of(&access))?, None),
        }
    }

    fn turn(&self, who: IpAddr) -> Result<Turn<'_>, (u16, String)> {
        Turn::take(&self.limit, who).ok_or_else(|| {
            (
                429,
                err("too many sign-in requests from here; wait a minute and try again"),
            )
        })
    }

    fn signed_in(&self, email: String, att: Option<&Attestation>) -> Answer {
        let registry = locked(&self.reg);
        reg(registry.0.sign_in(&Verified(email), "", att))
            .and_then(|(p, t)| json(200, serde_json::json!({"person": p, "session": t})))
    }
}

/// A registry call, in the registry's turn.
fn route(
    registry: &Registry<SqliteStore>,
    mailer: &dyn Mailer,
    m: &str,
    path: &str,
    auth: Option<&str>,
    body: &[u8],
) -> Answer {
    match (m, path) {
        ("POST", "/v1/nonce") => {
            let b = body_of::<NonceReq>(body)?;
            let owner = match auth {
                Some(t) => reg(registry.session(t))?
                    .map(|(p, _)| p.id)
                    .ok_or((401, err("sign in first")))?,
                None => match b.email.as_deref() {
                    Some(email) => {
                        match reg(registry.store.person_by_email(&email.trim().to_lowercase()))? {
                            Some(p) => p.id,
                            None => format!("nobody:{}", email.trim().to_lowercase()),
                        }
                    }
                    None => return Err((400, err("give an email or sign in first"))),
                },
            };
            reg(registry.issue_nonce(&owner, b.purpose)).and_then(|(nonce, expires_at)| {
                json(
                    200,
                    serde_json::json!({"nonce": nonce, "expires_at": expires_at}),
                )
            })
        }
        ("POST", "/v1/signin/code") => {
            reg(registry.email_code_start(mailer, &body_of::<EmailReq>(body)?.email))
                .map(|()| (204, String::new()))
        }
        ("POST", "/v1/signin") => {
            let b = body_of::<SigninReq>(body)?;
            reg(registry.email_code_finish(&b.email, &b.code, b.attestation.as_ref()))
                .and_then(|(p, t)| json(200, serde_json::json!({"person": p, "session": t})))
        }
        ("GET", "/v1/session") => match reg(registry.session(token(auth)?))? {
            Some((p, s)) => json(
                200,
                serde_json::json!({"person": p, "machine": s.machine.map(|k| k.to_hex()), "expires_at": s.expires_at}),
            ),
            None => Err((401, err("sign in first"))),
        },
        ("POST", "/v1/session/bind") => {
            reg(registry.bind_session(token(auth)?, &body_of::<AttReq>(body)?.attestation))
                .and_then(|s| {
                    json(
                        200,
                        serde_json::json!({"machine": s.machine.map(|k| k.to_hex())}),
                    )
                })
        }
        ("GET", "/v1/machines") => reg(registry.machines(token(auth)?))
            .and_then(|ms| json(200, serde_json::json!({"machines": ms}))),
        ("POST", "/v1/machines") => {
            reg(registry.register_machine(token(auth)?, &body_of::<AttReq>(body)?.attestation))
                .and_then(|m| json(200, serde_json::json!(m)))
        }
        ("POST", "/v1/machines/relay") => {
            reg(registry.publish_relay(token(auth)?, &body_of::<AttReq>(body)?.attestation))
                .map(|()| (204, String::new()))
        }
        ("POST", "/v1/machines/admit") => {
            let b = body_of::<AdmitReq>(body)?;
            reg(registry.admit_machine(
                token(auth)?,
                &b.key,
                b.circle.as_deref(),
                Some(&b.attestation),
            ))
            .and_then(|m| json(200, serde_json::json!(m)))
        }
        ("POST", "/v1/machines/revoke") => {
            let b = body_of::<RevokeReq>(body)?;
            reg(registry.revoke_machine(token(auth)?, &b.key, b.attestation.as_ref()))
                .map(|()| (204, String::new()))
        }
        ("POST", "/v1/signout") => {
            reg(registry.sign_out_everywhere(token(auth)?)).map(|()| (204, String::new()))
        }
        _ => Err((404, err("no such call"))),
    }
}
