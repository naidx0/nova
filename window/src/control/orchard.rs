//! A made-up service on this computer that wants to know who comes, with its own sign-in: what a browser would do there is
//! `allow` and `deny`. The engine's side of it is proven in `crates/nova-host/tests/servers/sign_in.rs`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

pub struct Orchard {
    at: String,
    /// It throws out everybody who was let in before.
    forgets: AtomicBool,
    holds: AtomicBool,
    calls: Mutex<Vec<String>>,
    looks: AtomicUsize,
}

/// A status, a line of its own for the head, and the words.
type Answer = Option<(u16, String, String)>;

/// Answers at this door until the test is over. `says` hears the path, who comes and what was sent along.
pub fn serve(door: TcpListener, says: impl Fn(&str, &str, &[u8]) -> Answer + Send + Sync + 'static) {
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
        let (status, own, words) = says(head.split_whitespace().nth(1)?, of("authorization"), &body)?;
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
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Arc::new(Self {
            at: format!("http://{}", door.local_addr().unwrap()),
            forgets: AtomicBool::default(),
            holds: AtomicBool::default(),
            calls: Mutex::default(),
            looks: AtomicUsize::default(),
        });
        let it = Arc::clone(&site);
        serve(door, move |path, bearer, body| {
            while it.holds.load(SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            it.answer(path, bearer, body)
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

    /// It answers nobody until it is told to.
    pub fn holds(&self, all: bool) {
        self.holds.store(all, SeqCst);
    }

    /// The tools that were used, one after the other.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    /// So often somebody asked what it can do.
    pub fn looks(&self) -> usize {
        self.looks.load(SeqCst)
    }

    fn answer(&self, path: &str, bearer: &str, body: &[u8]) -> Answer {
        let at = &self.at;
        let page = |name: &str| format!("{at}/{name}");
        let path = if path == "/mcp?project_ref=orchard" { "/mcp" } else { path };
        let (status, says) = match path {
            "/mcp" if bearer.is_empty() || self.forgets.load(SeqCst) => (401, Value::Null),
            "/mcp" => {
                let asked: Value = serde_json::from_slice(body).ok()?;
                if asked["method"] == "tools/list" {
                    self.looks.fetch_add(1, SeqCst);
                }
                let result = match asked["method"].as_str()? {
                    "initialize" => {
                        json!({"protocolVersion": asked["params"]["protocolVersion"], "capabilities": {"tools": {}}})
                    }
                    "tools/list" => json!({"tools": [
                        {"name": "count", "description": "Count the apples", "inputSchema": {"type": "object"}, "annotations": {"readOnlyHint": true}},
                        {"name": "plant", "description": "Plant one more tree", "inputSchema": {"type": "object"}}]}),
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
