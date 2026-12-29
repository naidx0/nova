//! A made-up service on this computer that wants to know who comes, with its own sign-in: what a browser would do there is
//! `allow` and `deny`. The engine's side of it is proven in `crates/nova-host/tests/servers/sign_in.rs`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

pub struct Orchard {
    at: String,
    read: &'static str,
    public: bool,
    /// It throws out everybody who was let in before.
    forgets: AtomicBool,
    unavailable: AtomicBool,
    requests: AtomicUsize,
    listed: AtomicBool,
    calls: Mutex<Vec<String>>,
}

/// A status, a line of its own for the head, and the words.
type Answer = Option<(u16, String, String)>;

/// Answers at this door until the test is over. `says` hears the path, who comes and what was sent along.
pub fn serve(door: TcpListener, says: impl Fn(&str, &str, &[u8]) -> Answer + Send + Sync + 'static) {
    serve_with(door, "authorization", says);
}

fn serve_with(
    door: TcpListener,
    header: &'static str,
    says: impl Fn(&str, &str, &[u8]) -> Answer + Send + Sync + 'static,
) {
    let answer = Arc::new(move |stream: TcpStream| {
        let (mut stream, mut head) = (BufReader::new(stream), String::new());
        while stream.read_line(&mut head).ok()? > 2 {}
        let of = |name: &str| {
            head.lines()
                .filter_map(|it| it.split_once(':'))
                .find(|it| it.0.eq_ignore_ascii_case(name))
                .map_or("", |it| it.1.trim())
        };
        let mut body = vec![0; of("content-length").parse().unwrap_or_default()];
        stream.read_exact(&mut body).ok()?;
        let (status, own, words) = says(head.split_whitespace().nth(1)?, of(header), &body)?;
        let head = format!(
            "HTTP/1.1 {status} Answer\r\n{own}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            words.len()
        );
        stream.get_mut().write_all((head + &words).as_bytes()).ok()
    });
    std::thread::spawn(move || {
        door.incoming().flatten().for_each(|stream| {
            let answer = Arc::clone(&answer);
            std::thread::spawn(move || answer(stream));
        })
    });
}

impl Orchard {
    pub fn open() -> Arc<Self> {
        Self::offering("count", false)
    }

    pub fn offering(read: &'static str, public: bool) -> Arc<Self> {
        Self::checked(read, public, "authorization", None)
    }

    pub fn checked(read: &'static str, public: bool, header: &'static str, expected: Option<String>) -> Arc<Self> {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Arc::new(Self {
            at: format!("http://{}", door.local_addr().unwrap()),
            read,
            public,
            forgets: AtomicBool::default(),
            unavailable: AtomicBool::default(),
            requests: AtomicUsize::default(),
            listed: AtomicBool::default(),
            calls: Mutex::default(),
        });
        let it = Arc::clone(&site);
        serve_with(door, header, move |path, value, body| {
            it.requests.fetch_add(1, SeqCst);
            if expected.as_deref().is_some_and(|expected| expected != value) {
                return Some((403, String::new(), String::new()));
            }
            it.answer(path, value, body)
        });
        site
    }

    pub fn link(&self) -> String {
        format!("{}/mcp", self.at)
    }

    /// Whom it let in has to come again, and nobody is let in until it is told not to.
    pub fn forgets(&self, all: bool) {
        self.forgets.store(all, SeqCst);
    }

    pub fn unavailable(&self, away: bool) {
        self.unavailable.store(away, SeqCst);
    }

    pub fn requests(&self) -> usize {
        self.requests.load(SeqCst)
    }

    pub fn listed(&self) -> bool {
        self.listed.load(SeqCst)
    }

    /// Load this service's consent page before returning to the app.
    pub fn consent(&self, visit: &str) -> bool {
        let Some(path) = visit.strip_prefix(&self.at).filter(|path| path.starts_with("/allow?")) else {
            return false;
        };
        let place = self.at.strip_prefix("http://").unwrap();
        let mut way = TcpStream::connect(place).unwrap();
        write!(way, "GET {path} HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n\r\n").unwrap();
        let mut said = String::new();
        way.read_to_string(&mut said).unwrap();
        said.starts_with("HTTP/1.1 200 ")
    }

    /// The tools that were used, one after the other.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn answer(&self, path: &str, bearer: &str, body: &[u8]) -> Answer {
        let at = &self.at;
        let page = |name: &str| format!("{at}/{name}");
        let (status, says) = match path {
            "/mcp" if self.unavailable.load(SeqCst) => (503, Value::Null),
            "/mcp" if !self.public && (bearer.is_empty() || self.forgets.load(SeqCst)) => (401, Value::Null),
            "/mcp" if self.public && !bearer.is_empty() => (403, Value::Null),
            "/mcp" => {
                let asked: Value = serde_json::from_slice(body).ok()?;
                let result = match asked["method"].as_str()? {
                    "initialize" => {
                        json!({"protocolVersion": asked["params"]["protocolVersion"], "capabilities": {"tools": {}}})
                    }
                    "tools/list" => {
                        self.listed.store(true, SeqCst);
                        json!({"tools": [
                        {"name": self.read, "description": if self.read == "count" { "Count the apples" } else { self.read },
                            "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": true}},
                        {"name": "plant", "description": "Plant one more tree", "inputSchema": {"type": "object"}}]})
                    }
                    "tools/call" => {
                        self.calls.lock().unwrap().push(asked["params"]["name"].as_str()?.into());
                        json!({"content": [{"type": "text", "text": "Twelve apples."}]})
                    }
                    _ => Value::Null,
                };
                if result.is_null() {
                    (202, Value::Null)
                } else {
                    (200, json!({"jsonrpc": "2.0", "id": asked["id"], "result": result}))
                }
            }
            "/garden" => (200, json!({"resource": self.link(), "authorization_servers": [at]})),
            "/.well-known/oauth-authorization-server" => (
                200,
                json!({"issuer": at, "authorization_endpoint": page("allow"), "token_endpoint": page("token"),
                    "registration_endpoint": page("register"), "code_challenge_methods_supported": ["S256"]}),
            ),
            path if path.starts_with("/allow?") => {
                let has = |pair| path[7..].split('&').any(|it| it == pair);
                let valid = has("client_id=orchard-nova")
                    && has("response_type=code")
                    && has("code_challenge_method=S256")
                    && path.contains("code_challenge=")
                    && path.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A");
                (if valid { 200 } else { 400 }, json!({"allow": valid}))
            }
            "/register" => (201, json!({"client_id": "orchard-nova"})),
            "/token" if String::from_utf8_lossy(body).contains("refresh_token") => {
                (400, json!({"error": "invalid_grant"}))
            }
            "/token" => (
                200,
                json!({"access_token": "an-apple", "refresh_token": "a-pear", "token_type": "Bearer", "expires_in": 3600}),
            ),
            _ => (404, Value::Null),
        };
        let ask = if status == 401 {
            format!("WWW-Authenticate: Bearer resource_metadata=\"{at}/garden\"\r\n")
        } else {
            String::new()
        };
        Some((status, ask, says.to_string()))
    }
}

/// The person presses Allow on that page: the browser comes back to where the page was told.
pub fn allow(visit: &str) {
    back(visit, "code=a-seed");
}

pub fn deny(visit: &str) {
    back(visit, "error=access_denied");
}

fn back(visit: &str, with: &str) {
    let part = |name: &str| {
        let raw = visit.split(['?', '&']).find_map(|it| it.strip_prefix(name)?.strip_prefix('=')).unwrap();
        raw.replace("%3A", ":").replace("%2F", "/")
    };
    let to = part("redirect_uri");
    let place = to.trim_start_matches("http://").trim_end_matches('/');
    let mut way = TcpStream::connect(place).unwrap();
    write!(way, "GET /?{with}&state={} HTTP/1.1\r\nHost: {place}\r\nConnection: close\r\n\r\n", part("state")).unwrap();
    let mut said = String::new();
    way.read_to_string(&mut said).unwrap();
}
