//! A service, its sign-in server and the browser return. A new set of pretend credentials for each run, only in memory.
use super::*;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use nova_model::servers::Login;
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::Barrier,
};
use url::{Url, form_urlencoded};

#[derive(Clone, Copy, PartialEq)]
enum Discovery {
    Exact,
    Root,
    Parent,
    Old,
    Different,
    Longer,
    Prefix,
    Busy,
    PathBusy,
    /// Where its sign-in is it does not say, and each page that could tell answers with this.
    Pages(u16),
    ExplicitMissing,
    DifferentIssuer,
}

pub(super) struct Orchard {
    discovery: Discovery,
    at: String,
    back: Mutex<String>,
    challenge: Mutex<String>,
    code: String,
    access: [String; 3],
    refresh: [String; 2],
    codes: AtomicUsize,
    renewals: AtomicUsize,
    calls: AtomicUsize,
    wait: Barrier,
    expires: AtomicBool,
    /// It is a Linear with one issue, and has this said on it.
    pub(super) said: Option<Mutex<Vec<Value>>>,
}

impl Orchard {
    async fn open() -> Arc<Self> {
        Self::with(Discovery::Exact).await
    }

    /// A Linear where somebody asks something, and that wants an Allow of its own for what changes something.
    pub(super) async fn linear(said: Value) -> Arc<Self> {
        Self::of(Discovery::Exact, Some(Mutex::new(vec![said]))).await
    }

    async fn with(discovery: Discovery) -> Arc<Self> {
        Self::of(discovery, None).await
    }

    async fn of(discovery: Discovery, said: Option<Mutex<Vec<Value>>>) -> Arc<Self> {
        let at = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let word = || uuid::Uuid::now_v7().to_string();
        // As Linear and all others on Cloudflare's kit make them: whose it is, which sign-in, and the secret.
        let three = || format!("{}:{}:{}", word(), word(), word());
        let site = Arc::new(Self {
            discovery,
            at: format!("http://{}", at.local_addr().unwrap()),
            back: Mutex::default(),
            challenge: Mutex::default(),
            code: three(),
            access: [three(), word(), three()],
            refresh: std::array::from_fn(|_| three()),
            codes: AtomicUsize::default(),
            renewals: AtomicUsize::default(),
            calls: AtomicUsize::default(),
            wait: Barrier::new(2),
            expires: AtomicBool::default(),
            said,
        });
        let it = site.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = at.accept().await {
                tokio::spawn(it.clone().answer(stream));
            }
        });
        site
    }

    fn resource(&self) -> String {
        let path = match self.discovery {
            Discovery::Parent => "/fruit/mcp",
            Discovery::Prefix => "/mcp2",
            _ => "/mcp",
        };
        format!("{}{path}", self.at)
    }

    fn target(&self) -> String {
        match self.discovery {
            Discovery::Parent => format!("{}/fruit", self.at),
            Discovery::Root => self.at.clone(),
            Discovery::Longer => format!("{}/mcp2", self.at),
            Discovery::Prefix => format!("{}/mcp", self.at),
            Discovery::Different => "https://different.invalid/mcp".into(),
            _ => self.resource(),
        }
    }

    fn issuer(&self) -> String {
        if matches!(self.discovery, Discovery::Old | Discovery::Busy | Discovery::PathBusy | Discovery::ExplicitMissing)
        {
            self.at.clone()
        } else {
            format!("{}/orchard", self.at)
        }
    }

    async fn add(&self, w: &mut Window, at: &Path) -> ServerId {
        let name = if self.said.is_some() { "linear" } else { "orchard" };
        let config = json!({"mcpServers":{name:{"url":self.resource()}}});
        let id = add(at, &config.to_string()).await.unwrap()[0];
        fails(w, id, "Sign in").await;
        assert_eq!(w.servers[&id].login, Some(Login::Needed));
        assert!(self.back.lock().unwrap().is_empty(), "registration before a press");
        id
    }

    async fn answer(self: Arc<Self>, stream: TcpStream) {
        let mut stream = BufReader::new(stream);
        let mut first = String::new();
        stream.read_line(&mut first).await.unwrap();
        let Some(path) = first.split_whitespace().nth(1) else { return };
        let mut length = 0;
        let mut bearer = String::new();
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap() == 0 {
                return;
            }
            let Some((name, value)) = line.split_once(':') else { break };
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap(),
                "authorization" => bearer = value.trim().to_owned(),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.unwrap();
        assert!(format!("{}{path}", self.at) == self.resource() || bearer.is_empty());
        let (status, answer) = match path {
            "/mcp" | "/fruit/mcp" | "/mcp2" => self.mcp(&bearer, serde_json::from_slice(&body).unwrap()).await,
            page if page.contains("/.well-known/") && matches!(self.discovery, Discovery::Pages(_)) => {
                let Discovery::Pages(status) = self.discovery else { unreachable!() };
                (status, Value::Null)
            }
            "/garden" if self.discovery == Discovery::Busy => (503, Value::Null),
            "/garden" if self.discovery == Discovery::ExplicitMissing => (404, Value::Null),
            "/.well-known/oauth-protected-resource/mcp" if self.discovery == Discovery::PathBusy => (503, Value::Null),
            "/garden" => (
                200,
                json!({"resource":self.target(),"authorization_servers":[self.issuer()],
                "scopes_supported":["fruit.read","fruit.write"]}),
            ),
            "/.well-known/oauth-authorization-server/orchard" | "/.well-known/oauth-authorization-server" => (
                200,
                json!({
                    "issuer":if self.discovery==Discovery::DifferentIssuer {self.at.clone()} else {self.issuer()},"authorization_endpoint":format!("{}/allow",self.at),
                    "token_endpoint":format!("{}/token",self.at),"registration_endpoint":format!("{}/register",self.at),
                    "code_challenge_methods_supported":["S256"],"authorization_response_iss_parameter_supported":true
                }),
            ),
            "/register" => {
                let request: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(request["client_name"], "Nova");
                assert_eq!(request["token_endpoint_auth_method"], "none");
                let back = request["redirect_uris"][0].as_str().unwrap();
                assert!(back.starts_with("http://127.0.0.1:") && back.ends_with('/'));
                *self.back.lock().unwrap() = back.into();
                (201, json!({"client_id":"orchard-nova","redirect_uris":[back],"token_endpoint_auth_method":"none"}))
            }
            "/token" => self.token(&body),
            _ => (404, Value::Null),
        };
        let ask = if status == 401
            && matches!(self.discovery, Discovery::Old | Discovery::PathBusy | Discovery::Pages(_))
        {
            "WWW-Authenticate: Bearer scope=\"fruit.read\"\r\n".into()
        } else if status == 401 {
            format!(
                "WWW-Authenticate: Bearer realm=\"orchard, fruit\", scope=\"fruit.read fruit.write\", resource_metadata=\"{}/garden\"\r\n",
                self.at
            )
        } else {
            String::new()
        };
        let raw = answer.to_string();
        let http = format!(
            "HTTP/1.1 {status} Answer\r\n{ask}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{raw}",
            raw.len()
        );
        _ = stream.get_mut().write_all(http.as_bytes()).await;
    }

    fn token(&self, body: &[u8]) -> (u16, Value) {
        let form = form_urlencoded::parse(body).into_owned().collect::<HashMap<_, _>>();
        assert_eq!(form["resource"], self.target());
        assert_eq!(form["client_id"], "orchard-nova");
        assert!(!form.contains_key("client_secret"));
        let n = match form["grant_type"].as_str() {
            "authorization_code" => {
                let codes = self.codes.fetch_add(1, SeqCst);
                assert_eq!(codes.min(usize::from(self.said.is_none())), 0);
                assert!(form["code"] == self.code);
                assert_eq!(form["redirect_uri"], *self.back.lock().unwrap());
                let verifier = form["code_verifier"].as_bytes();
                assert!((43..=128).contains(&verifier.len()));
                let expected = URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier));
                assert!(expected == *self.challenge.lock().unwrap());
                codes
            }
            "refresh_token" => {
                let n = self.renewals.fetch_add(1, SeqCst);
                if self.refresh.get(n) != form.get("refresh_token")
                    || n >= self.refresh.len()
                    || (n > 0 && self.expires.load(SeqCst))
                {
                    return (400, json!({"error":"invalid_grant"}));
                }
                n + 1
            }
            _ => panic!("wrong grant"),
        };
        let seconds = if self.expires.load(SeqCst) && n == 0 { 0 } else { 3600 };
        (
            200,
            json!({"access_token":self.access[n],"refresh_token":self.refresh[n.min(1)],"token_type":"Bearer","expires_in":seconds}),
        )
    }

    async fn mcp(&self, bearer: &str, request: Value) -> (u16, Value) {
        let denied = (401, Value::Null);
        let Some(n) = self.access.iter().position(|word| bearer.strip_prefix("Bearer ") == Some(word)) else {
            return denied;
        };
        let result = match request["method"].as_str().unwrap() {
            "tools/list" if self.said.is_some() => json!({"tools": super::came::linear_tools()}),
            "tools/call" if self.said.is_some() => self.linear_says(&request["params"], n),
            "initialize" => json!({"protocolVersion":request["params"]["protocolVersion"],"capabilities":{"tools":{}}}),
            "notifications/initialized" => return (202, Value::Null),
            "tools/list" => {
                json!({"tools":[{"name":"count","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}},
                {"name":"pick","inputSchema":{"type":"object"}}]})
            }
            "tools/call" => {
                self.calls.fetch_add(1, SeqCst);
                if n == 0 {
                    self.wait.wait().await;
                    return denied;
                }
                if request["params"]["arguments"]["end"] == true {
                    return denied;
                }
                json!({"content":[{"type":"text","text":"Three apples"}]})
            }
            _ => return (400, Value::Null),
        };
        (200, json!({"jsonrpc":"2.0","id":request["id"],"result":result}))
    }

    fn linear_says(&self, params: &Value, n: usize) -> Value {
        let mut said = self.said.as_ref().unwrap().lock().unwrap();
        let answer = match params["name"].as_str().unwrap() {
            "list_issues" => json!([super::came::issue(12, 10)]),
            "create_comment" if n > 0 => {
                let (id, body) = (format!("me-{}", said.len()), &params["arguments"]["body"]);
                said.push(json!({"id": id, "body": body, "createdAt": super::came::ago(0), "author": {"id": "me", "name": "Me"}}));
                Value::Null
            }
            // Its first sign-in was only for reading.
            "create_comment" => panic!("nothing goes there before the Allow"),
            _ => said.clone().into(),
        };
        json!({"content":[{"type":"text","text":answer.to_string()}]})
    }

    async fn visit(&self, at: &Path, id: ServerId) -> Url {
        self.visit_for(at, id, "fruit.read").await
    }

    pub(super) async fn visit_for(&self, at: &Path, id: ServerId, scope: &str) -> Url {
        let mut raw = Raw::open(at).await;
        raw.say(&Up::Get { id: 7, get: Get::Server(AskServer::SignIn { server: id }) });
        let url = loop {
            match raw.hear().await {
                Down::Got { got: Ok(Got::Visit(url)), .. } => break Url::parse(&url.0).unwrap(),
                Down::Got { got: Err(no), .. } => panic!("could not sign in: {}", no.words),
                _ => {}
            }
        };
        assert_eq!(url.path(), "/allow");
        let query = url.query_pairs().into_owned().collect::<HashMap<_, _>>();
        assert_eq!(query["resource"], self.target());
        // It offers to write, too, and Nova does not ask for that.
        assert_eq!(query["scope"], scope);
        assert_eq!(query["client_id"], "orchard-nova");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(!query.contains_key("code_verifier") && query["state"].len() >= 22);
        assert_eq!(query["redirect_uri"], *self.back.lock().unwrap());
        *self.challenge.lock().unwrap() = query["code_challenge"].clone();
        let mut back = Url::parse(&query["redirect_uri"]).unwrap();
        back.query_pairs_mut().append_pair("state", &query["state"]).append_pair("iss", &self.issuer());
        back
    }

    /// The person presses Allow.
    pub(super) async fn allow(&self, mut back: Url) {
        back.query_pairs_mut().append_pair("code", &self.code);
        assert!(reply(&back).await);
    }

    pub(super) async fn signed_in(&self, w: &mut Window, at: &Path) -> ServerId {
        let id = self.add(w, at).await;
        let back = self.visit(at, id).await;
        self.allow(back.clone()).await;
        works(w, id).await;
        assert_eq!(w.servers[&id].login, Some(Login::Saved));
        assert_eq!(w.servers[&id].tools[0].name, if self.said.is_some() { "list_issues" } else { "count" });
        assert_eq!(self.codes.load(SeqCst), 1);
        assert!(TcpStream::connect(("127.0.0.1", back.port().unwrap())).await.is_err());
        id
    }

    fn private(&self, at: &Path) {
        for word in self.access.iter().chain(&self.refresh).chain([&self.code]) {
            assert!(holds(at, word).is_empty(), "a sign-in was written to the project");
        }
    }
}

async fn reply(back: &Url) -> bool {
    let port = back.port().unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let line =
        format!("GET /?{} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n", back.query().unwrap());
    stream.write_all(line.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    assert!(!response.contains(back.query().unwrap()));
    response.starts_with("HTTP/1.1 200 ")
}

#[tokio::test]
async fn only_the_local_window_can_ask_for_a_missing_service() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut raw = Raw::open(folder.path()).await;
    raw.say(&Up::Get { id: 7, get: Get::Server(AskServer::SignIn { server: ServerId::new() }) });
    loop {
        if let Down::Got { id: 7, got, .. } = raw.hear().await {
            assert_eq!(got.unwrap_err().code, NoCode::Missing);
            break;
        }
    }
}

#[tokio::test]
async fn sign_in_accepts_the_service_root_and_a_whole_parent_path() {
    for how in [Discovery::Root, Discovery::Parent] {
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path();
        let _engine = Engine::start(at);
        let site = Orchard::with(how).await;
        site.signed_in(&mut Window::open(at), at).await;
    }
}

#[tokio::test]
async fn sign_in_uses_the_older_service_origin_when_both_resource_pages_are_absent() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let site = Orchard::with(Discovery::Old).await;
    site.signed_in(&mut Window::open(at), at).await;
}

/// Too slow or asked too often says nothing about whether there is a sign-in: nobody has to look for a key then.
#[tokio::test]
async fn only_a_service_that_says_it_has_no_sign_in_wants_a_key() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let mut said = vec![];
    for status in [404, 408, 429] {
        let site = Orchard::with(Discovery::Pages(status)).await;
        let server = site.add(&mut w, at).await;
        let mut raw = Raw::open(at).await;
        raw.say(&Up::Get { id: 7, get: Get::Server(AskServer::SignIn { server }) });
        said.push(loop {
            if let Down::Got { id: 7, got, .. } = raw.hear().await {
                break got.unwrap_err().words;
            }
        });
    }
    let away = "The sign-in service did not answer. Try again.";
    assert_eq!(said, [nova_model::servers::NO_SIGN_IN, away, away]);
}

#[tokio::test]
async fn sign_in_refuses_another_origin_partial_paths_wrong_issuers_and_broken_metadata() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    for how in [
        Discovery::Different,
        Discovery::Longer,
        Discovery::Prefix,
        Discovery::DifferentIssuer,
        Discovery::Busy,
        Discovery::PathBusy,
        Discovery::ExplicitMissing,
    ] {
        let site = Orchard::with(how).await;
        let server = site.add(&mut w, at).await;
        let mut raw = Raw::open(at).await;
        raw.say(&Up::Get { id: 7, get: Get::Server(AskServer::SignIn { server }) });
        loop {
            if let Down::Got { id: 7, got, .. } = raw.hear().await {
                assert!(got.is_err());
                break;
            }
        }
        assert!(site.back.lock().unwrap().is_empty(), "unexpected registration");
        assert_eq!(site.codes.load(SeqCst), 0);
    }
}

#[tokio::test]
async fn the_engine_replaces_an_expired_grant_and_asks_me_again_only_after_revocation() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    site.expires.store(true, SeqCst);
    let id = site.signed_in(&mut w, at).await;
    assert_eq!(site.renewals.load(SeqCst), 1, "before the first tool");
    let thread = w.thread().await;
    assert_eq!(answer(&mut w, thread, "use orchard count {}").await, "Three apples");
    let refused = answer(&mut w, thread, r#"use orchard count {"end":true}"#).await;
    assert!(refused.starts_with("No: "));
    fails(&mut w, id, "Sign in again").await;
    assert_eq!(w.servers[&id].login, Some(Login::Expired));
    assert!(w.servers[&id].tools.is_empty());
    assert_eq!(site.calls.load(SeqCst), 2, "no replay after a revoked sign-in");
    assert_eq!(site.renewals.load(SeqCst), 2);
    site.private(at);
}

/// As on a Mac after an update: the keychain would ask the person, and Nova does not let it.
#[tokio::test]
async fn a_sign_in_that_an_older_nova_kept_says_so_and_one_can_sign_in_again() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.signed_in(&mut w, at).await;
    std::fs::write(at.join("older-keys"), "").unwrap();
    w.ok(Act::Server(DoServer::Try { id })).await;
    fails(&mut w, id, "An older Nova kept this").await;
    assert_eq!(w.servers[&id].login, Some(Login::Expired), "its row has the button");
    _ = site.visit(at, id).await;
}

/// The service keeps the two rights apart, so the switch asks for the second one: with one more Allow.
#[tokio::test]
async fn who_lets_agents_change_things_signs_in_once_more_where_the_service_keeps_that_apart() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.signed_in(&mut w, at).await;
    assert!(w.servers[&id].apart && w.servers[&id].may() == May::Reads);
    let thread = w.thread().await;
    let reads = "Servers: orchard (count)";
    assert_eq!(answer(&mut w, thread, "servers").await, reads);
    w.ok(Act::Server(DoServer::May { id, may: May::Agents })).await;
    assert!(w.servers[&id].asks() && w.servers[&id].login == Some(Login::Saved), "it reads on until the browser asked");
    assert_eq!(answer(&mut w, thread, "servers").await, reads);
    // The browser asks for both now. Who says no there has what they had.
    _ = site.visit_for(at, id, "fruit.read fruit.write").await;
    w.ok(Act::Server(DoServer::SignOut { id })).await;
    works(&mut w, id).await;
    assert_eq!((w.servers[&id].login, w.servers[&id].may()), (Some(Login::Saved), May::Reads));
    assert_eq!(answer(&mut w, thread, "servers").await, reads);
    // Signed out for good it asks for no more than reading again.
    w.ok(Act::Server(DoServer::SignOut { id })).await;
    assert_eq!(w.servers[&id].login, Some(Login::Needed));
    _ = site.visit(at, id).await;
    // While that is open more is wanted: the browser is asked anew.
    w.ok(Act::Server(DoServer::May { id, may: May::Agents })).await;
    fails(&mut w, id, "Sign in once more").await;
    _ = site.visit_for(at, id, "fruit.read fruit.write").await;
    site.private(at);
}

#[tokio::test]
async fn stop_blocks_a_retry_but_the_next_turn_can_renew_the_same_sign_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    site.signed_in(&mut w, at).await;
    let thread = w.thread().await;
    w.say(thread, "deaf\nuse orchard count {}").await;
    w.until("the first request", |_| site.calls.load(SeqCst) == 1).await;
    w.ok(Act::Stop { thing: thread }).await;
    // The server now declines the first request. The agent itself still waits for the answer.
    tokio::time::timeout(LONG_ENOUGH, site.wait.wait()).await.unwrap();
    w.ended(thread, 1).await;
    assert_eq!(site.renewals.load(SeqCst), 0);
    assert_eq!(site.calls.load(SeqCst), 1);

    w.say(thread, "use orchard count {}").await;
    w.until("a new request", |_| site.calls.load(SeqCst) == 2).await;
    tokio::time::timeout(LONG_ENOUGH, site.wait.wait()).await.unwrap();
    w.ended(thread, 2).await;
    assert_eq!(site.renewals.load(SeqCst), 1);
    assert_eq!(site.calls.load(SeqCst), 3);
    assert_eq!(w.words(thread).last(), Some(&"Three apples"));
}

#[tokio::test]
async fn two_relays_renew_the_same_sign_in_only_once() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let (mut a, mut b) = (Window::open(at), Window::open(at));
    let site = Orchard::open().await;
    let id = site.signed_in(&mut a, at).await;
    let (one, two) = (a.thread().await, b.thread().await);
    let count = "use orchard count {}";
    let (first, second) = tokio::join!(answer(&mut a, one, count), answer(&mut b, two, count));
    assert_eq!((first.as_str(), second.as_str()), ("Three apples", "Three apples"));
    assert_eq!(site.renewals.load(SeqCst), 1);
    assert_eq!(site.calls.load(SeqCst), 4);
    let no = answer(&mut a, one, r#"use orchard count {"end":true}"#).await;
    assert!(no.starts_with("No: "), "a second denial was ignored");
    assert_eq!(site.renewals.load(SeqCst), 2);
    assert_eq!(site.calls.load(SeqCst), 6, "at most one retry");
    a.ok(Act::Server(DoServer::SignOut { id })).await;
    fails(&mut a, id, "Sign in").await;
    assert_eq!(a.servers[&id].login, Some(Login::Needed));
    let another = a.thread().await;
    assert!(!answer(&mut a, another, "servers").await.contains("orchard"));
    site.private(at);
}

#[tokio::test]
async fn a_wrong_return_and_a_refusal_never_reach_the_token_endpoint() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.add(&mut w, at).await;
    for way in ["deny", "wrong issuer", "missing issuer"] {
        let mut back = site.visit(at, id).await;
        let state = back.query_pairs().find(|(k, _)| k == "state").unwrap().1.into_owned();
        let issuer = format!("{}/orchard", site.at);
        let mut other = back.clone();
        other
            .query_pairs_mut()
            .clear()
            .append_pair("state", "wrong")
            .append_pair("iss", &issuer)
            .append_pair("code", &site.code);
        assert!(!reply(&other).await, "wrong state");
        back.query_pairs_mut().clear().append_pair("state", &state);
        let why = if way == "deny" {
            back.query_pairs_mut().append_pair("iss", &issuer).append_pair("error", "access_denied");
            "did not allow"
        } else {
            if way == "wrong issuer" {
                back.query_pairs_mut().append_pair("iss", &site.at);
            }
            back.query_pairs_mut().append_pair("code", &site.code);
            "different"
        };
        assert!(!reply(&back).await);
        fails(&mut w, id, why).await;
        assert_eq!(w.servers[&id].login, Some(Login::Needed));
        assert_eq!(site.codes.load(SeqCst), 0);
    }
    site.private(at);
}

#[tokio::test]
async fn a_pending_sign_in_does_not_hold_up_another_service_after_a_failed_removal() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.signed_in(&mut w, at).await;
    fs::write(at.join("no-remove"), "").unwrap();
    w.ok(Act::Server(DoServer::SignOut { id })).await;
    let end = Instant::now() + LONG_ENOUGH;
    while !at.join("remove-failed").exists() {
        assert!(Instant::now() < end, "the store was never asked to remove the sign-in");
        w.wait(10).await;
    }
    let db =
        rusqlite::Connection::open_with_flags(at.join("nova.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let left = || {
        db.query_row("SELECT EXISTS(SELECT 1 FROM kept WHERE kind='server-left' AND id=?)", [id.0], |row| {
            row.get::<_, bool>(0)
        })
        .unwrap()
    };
    assert!(left());
    let _pending = site.visit(at, id).await;
    w.until("the next sign-in is open", |w| w.servers[&id].login == Some(Login::Waiting)).await;
    let shop = Shop::new();
    let second = add(at, &shop.config("shop")).await.unwrap()[0];
    let ready = tokio::time::timeout(Duration::from_secs(5), works(&mut w, second)).await;
    assert!(
        ready.is_ok(),
        "the other shop stayed {:?} while sign-in was {:?}",
        w.servers[&second].works,
        w.servers[&id].login
    );
    assert_eq!(w.servers[&id].login, Some(Login::Waiting));
    assert!(left());
    fs::remove_file(at.join("no-remove")).unwrap();
    w.ok(Act::Server(DoServer::SignOut { id })).await;
    let end = Instant::now() + LONG_ENOUGH;
    while left() {
        assert!(Instant::now() < end, "the old sign-in was never cleared after Cancel");
        w.wait(10).await;
    }
    site.private(at);
}

#[tokio::test]
async fn cancel_switch_off_a_dead_port_and_a_locked_store_leave_no_sign_in() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.add(&mut w, at).await;
    for act in [DoServer::SignOut { id }, DoServer::Switch { id, on: false }] {
        let back = site.visit(at, id).await;
        w.until("a pending sign-in", |w| w.servers[&id].login == Some(Login::Waiting)).await;
        w.ok(Act::Server(act)).await;
        w.until("cancelled", |w| w.servers[&id].login == Some(Login::Needed)).await;
        let end = Instant::now() + LONG_ENOUGH;
        while TcpStream::connect(("127.0.0.1", back.port().unwrap())).await.is_ok() {
            assert!(Instant::now() < end, "the callback port stayed open");
            tokio::task::yield_now().await;
        }
        if !w.servers[&id].on {
            w.ok(Act::Server(DoServer::Switch { id, on: true })).await;
            fails(&mut w, id, "Sign in").await;
        }
    }
    let back = site.visit(at, id).await;
    drop(w);
    engine.kill_and_start();
    let mut w = Window::open(at);
    fails(&mut w, id, "did not finish").await;
    assert!(TcpStream::connect(("127.0.0.1", back.port().unwrap())).await.is_err());
    assert_eq!(site.codes.load(SeqCst), 0);
    fs::write(at.join("no-keys"), "").unwrap();
    let mut back = site.visit(at, id).await;
    back.query_pairs_mut().append_pair("code", &site.code);
    assert!(reply(&back).await);
    fails(&mut w, id, "key store").await;
    assert_eq!(w.servers[&id].login, Some(Login::Needed));
    assert_eq!(site.codes.load(SeqCst), 1);
    site.private(at);
}

/// Whoever signs out and presses Sign in right behind it waits for a moment and hears no refusal, though the store of the
/// computer still forgets the old key.
#[tokio::test]
async fn one_can_sign_in_right_behind_a_sign_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    fs::write(at.join("slow-keys"), "").unwrap();
    let _engine = Engine::start(at);
    let mut w = Window::open(at);
    let site = Orchard::open().await;
    let id = site.signed_in(&mut w, at).await;
    w.ok(Act::Server(DoServer::SignOut { id })).await;
    // The store has begun by now and needs longer than this.
    tokio::time::sleep(Duration::from_millis(200)).await;
    site.visit(at, id).await;
}
