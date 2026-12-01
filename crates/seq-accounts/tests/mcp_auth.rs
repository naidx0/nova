//! MCP authorization for an HTTP connector (#560): discovery from a 401's resource metadata, the loopback listener with
//! state and PKCE S256, the token kept under the connector's own key, and each refusal. The authorization server is a
//! fake `Fetch` (no real host); the browser is one real GET on the loopback port.
use seq_accounts::oauth::{self, mcp, mcp::Failed};
use seq_vault::MemStore;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::Duration;

/// A token value that must turn up in the credential store and nowhere else.
const MARK: &str = "tok-MARKER-560-q9";
const URL: &str = "https://mcp.example.test/mcp";
const PRM: &str = "https://mcp.example.test/.well-known/oauth-protected-resource/mcp";
const ASM: &str = "https://auth.example.test/.well-known/oauth-authorization-server";

/// The connector's metadata and its authorization server: every request is recorded.
struct Fake {
    docs: [Value; 2],
    token: Value,
    /// The token endpoint's failure instead of `token`.
    fail: Option<mcp::Failed>,
    /// The registration endpoint's answer when `docs` names one.
    register: Value,
    /// The registration answer echoes the posted `redirect_uris` back.
    echo: bool,
    /// The registration endpoint's failure instead of `register`.
    reg_fail: Option<mcp::Failed>,
    seen: Mutex<Vec<String>>,
}

fn fake() -> Fake {
    let a = "https://auth.example.test";
    let asm = json!({"issuer": a, "authorization_endpoint": format!("{a}/authorize"),
        "token_endpoint": format!("{a}/token"), "code_challenge_methods_supported": ["S256"]});
    Fake {
        docs: [json!({"resource": URL, "authorization_servers": [a]}), asm],
        token: json!({"access_token": MARK, "token_type": "Bearer", "scope": "read write"}),
        fail: None,
        register: json!({"client_id": "reg-cid"}),
        echo: true,
        reg_fail: None,
        seen: Mutex::default(),
    }
}

/// `fake()` with a `registration_endpoint` in its authorization-server metadata.
fn registering() -> Fake {
    let mut f = fake();
    f.docs[1]["registration_endpoint"] = json!("https://auth.example.test/register");
    f
}

impl mcp::Fetch for Fake {
    fn get_url(&self, url: &str) -> Result<String, Failed> {
        self.seen.lock().unwrap().push(format!("GET {url}"));
        let i = [PRM, ASM].iter().position(|u| *u == url);
        Ok(self.docs[i.ok_or(Failed::Status("404".into()))?].to_string())
    }
    fn post_form(&self, url: &str, form: &str) -> Result<String, Failed> {
        self.seen.lock().unwrap().push(format!("POST {url} {form}"));
        match &self.fail {
            Some(f) => Err(f.clone()),
            None => Ok(self.token.to_string()),
        }
    }
    fn post_json(&self, url: &str, body: &str) -> Result<String, Failed> {
        self.seen
            .lock()
            .unwrap()
            .push(format!("POSTJ {url} {body}"));
        match &self.reg_fail {
            Some(f) => Err(f.clone()),
            None => {
                let mut v = self.register.clone();
                if self.echo {
                    let b: Value = serde_json::from_str(body).unwrap_or_default();
                    v["redirect_uris"] = b["redirect_uris"].clone();
                }
                Ok(v.to_string())
            }
        }
    }
}

fn start(f: &Fake, url: &str, prm: Option<&str>) -> Result<mcp::Pending, String> {
    let p = mcp::start(f, "c-linear", url, prm, Some("read write"), Some("cid"));
    p.map_err(|e| e.to_string())
}

/// A start with no client id: registration runs (the `registration_endpoint` the `docs` name).
fn start_no_client(f: &Fake, url: &str, prm: Option<&str>) -> Result<mcp::Pending, String> {
    mcp::start(f, "c-linear", url, prm, Some("read write"), None).map_err(|e| e.to_string())
}

/// The percent-decoded value of `k` in a URL's query or in a form.
fn param(s: &str, k: &str) -> String {
    let q = s.split_once('?').map_or(s, |(_, q)| q);
    let v = q
        .split('&')
        .find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    let (v, mut out, mut i) = (v.unwrap_or_default().as_bytes(), vec![], 0);
    while i < v.len() {
        let hex = v.get(i + 1..i + 3).filter(|_| v[i] == b'%');
        let byte = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(byte.unwrap_or(v[i]));
        i += if byte.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap()
}

/// `finish` and its commit step, as the caller runs them (the commit under its store lock).
fn signed_in(p: mcp::Pending, f: &Fake, store: &dyn seq_vault::Store) -> seq_accounts::Result<()> {
    mcp::finish(p, Duration::from_secs(10), f).and_then(|c| c.run(store))
}

/// The browser coming back with `query` (`{state}` is the issued state): the result, the page it got, the authorize
/// URL and the port.
fn sign_in(f: &Fake, store: &MemStore, query: &str) -> (Result<(), String>, String, String, u16) {
    let (c, page, url, port) = finished(f, query);
    (
        c.and_then(|c| c.run(store).map_err(|e| e.to_string())),
        page,
        url,
        port,
    )
}

/// [`sign_in`] up to `finish`: its commit step, not run.
fn finished(f: &Fake, query: &str) -> (Result<mcp::Commit, String>, String, String, u16) {
    let p = start(f, URL, Some(PRM)).unwrap();
    let (url, port) = (p.auth_url.clone(), p.listener_port);
    let target = query.replace("{state}", &param(&url, "state"));
    let page = std::thread::spawn(move || {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else {
            return String::new();
        };
        let _ = write!(
            s,
            "GET /callback?{target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        );
        let mut page = String::new();
        let _ = s.read_to_string(&mut page);
        page
    });
    let r = mcp::finish(p, Duration::from_secs(10), f).map_err(|e| e.to_string());
    (r, page.join().unwrap(), url, port)
}

fn closed(port: u16) -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(3)).is_err()
}

#[test]
fn a_full_sign_in_keeps_the_bearer_token_under_the_connectors_own_key_and_nowhere_else() {
    let (f, store) = (fake(), MemStore::default());
    let (r, page, url, port) = sign_in(&f, &store, "code=the-code&state={state}");
    r.unwrap();
    let key = seq_vault::connector_name("c-linear", "Authorization").unwrap();
    let refresh_key = seq_vault::connector_name("c-linear", "Authorization-refresh").unwrap();
    assert_eq!(
        store.asked(),
        [refresh_key, key],
        "no refresh token came: the one kept before is deleted, then one write under the connector's own key"
    );
    let kept = seq_vault::connector_load_from(&store, "c-linear", "Authorization").unwrap();
    assert_eq!(kept, Some(format!("Bearer {MARK}")));
    // Discovery starts at the 401's resource metadata, then the issuer's metadata, then one POST.
    let seen = f.seen.lock().unwrap();
    assert_eq!(seen[..2], [format!("GET {PRM}"), format!("GET {ASM}")]);
    assert!(
        url.starts_with("https://auth.example.test/authorize?"),
        "{url}"
    );
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let want = [
        ("response_type", "code"),
        ("client_id", "cid"),
        ("resource", URL),
    ];
    let more = [
        ("code_challenge_method", "S256"),
        ("scope", "read write"),
        ("redirect_uri", &redirect),
    ];
    for (k, v) in want.into_iter().chain(more) {
        assert_eq!(param(&url, k), v, "{k}");
    }
    assert!(param(&url, "state").len() >= 32);
    let post = seen[2].strip_prefix("POST https://auth.example.test/token ");
    let post = post.expect("one POST, to the checked token endpoint");
    let verifier = param(post, "code_verifier");
    assert_eq!(oauth::challenge(&verifier), param(&url, "code_challenge"));
    let sent = [
        ("grant_type", "authorization_code"),
        ("code", "the-code"),
        ("resource", URL),
    ];
    for (k, v) in sent.into_iter().chain([("redirect_uri", &*redirect)]) {
        assert_eq!(param(post, k), v, "{k}");
    }
    assert_eq!(seen.len(), 3);
    assert!(page.contains(oauth::CLOSE_PAGE), "{page}");
    let leak = seen.iter().chain([&page]).any(|s| s.contains(MARK));
    assert!(!leak, "the token is in the store only");
    assert!(closed(port), "a second answer finds no listener");
}

#[test]
fn without_a_header_discovery_reads_the_well_known_path_and_debug_hides_the_state() {
    let f = fake();
    let p = start(&f, URL, None).unwrap();
    assert_eq!(f.seen.lock().unwrap()[0], format!("GET {PRM}"));
    assert!(!format!("{p:?}").contains(&param(&p.auth_url, "state")));
}

#[test]
fn an_untrusted_server_is_refused_in_one_plain_line_before_the_browser_opens() {
    // Document | field | JSON value | the refusal. The last five are an address a loose parser would misread.
    let cases = [
        "1|code_challenge_methods_supported|null|PKCE S256",
        r#"1|code_challenge_methods_supported|["plain"]|PKCE S256"#,
        r#"1|authorization_endpoint|"http://auth.example.test/a"|authorize endpoint is not https"#,
        r#"1|token_endpoint|"http://auth.example.test/t"|token endpoint is not https"#,
        r#"1|token_endpoint|"https://other.test/t"|on other.test, not on auth.example.test"#,
        r#"1|issuer|"https://other.test"|another issuer"#,
        r#"0|resource|"https://other.test/mcp"|for another server"#,
        r#"0|resource|"https://mcp.example.test/other"|for another server"#,
        r#"0|resource|"https://mcp.example.test/mcpx"|for another server"#,
        r#"0|authorization_servers|["http://auth.example.test"]|authorization server is not https"#,
        r#"1|authorization_endpoint|"https://auth.example.test@o.test/a"|authorize endpoint is not https"#,
        r#"1|token_endpoint|"https://auth.example.test\\@o.test/t"|token endpoint is not https"#,
        r#"1|token_endpoint|"https://o.test#@auth.example.test/t"|token endpoint is not https"#,
        r#"1|token_endpoint|"https://[::1]/t"|token endpoint is not https"#,
        r#"1|token_endpoint|"https://auth.example.test:8443/t"|on auth.example.test:8443, not on"#,
    ];
    for case in cases {
        let [doc, k, v, want] = case.splitn(4, '|').collect::<Vec<_>>()[..] else {
            panic!("{case}")
        };
        let mut f = fake();
        f.docs[(doc == "1") as usize][k] = serde_json::from_str(v).unwrap();
        let e = start(&f, URL, Some(PRM)).unwrap_err();
        assert!(
            e.contains(want) && e.ends_with("sign-in refused") && !e.contains('\n'),
            "{e}"
        );
        assert!(
            !f.seen.lock().unwrap().iter().any(|s| s.starts_with("POST")),
            "{k}"
        );
    }
    // A plain http connector or resource metadata address is refused before anything is read.
    let f = fake();
    let e = start(&f, "http://mcp.example.test/mcp", None).unwrap_err();
    assert!(e.contains("the connector is not https"), "{e}");
    let e = start(&f, URL, Some("http://mcp.example.test/m")).unwrap_err();
    assert!(e.contains("the resource metadata is not https"), "{e}");
    assert!(f.seen.lock().unwrap().is_empty());
    // Not flagged: the same origin written with capitals and its default port.
    let mut f = fake();
    f.docs[1]["token_endpoint"] = json!("https://AUTH.example.test:443/token");
    assert!(start(&f, URL, Some(PRM)).is_ok());
    // Not flagged: resource metadata for the connector's origin, a path above the connector's own.
    let mut f = fake();
    f.docs[0]["resource"] = json!("https://mcp.example.test/");
    assert!(start(&f, URL, Some(PRM)).is_ok());
}

#[test]
fn a_wrong_state_or_no_answer_in_time_is_refused_and_nothing_is_exchanged_or_kept() {
    let (f, store) = (fake(), MemStore::default());
    let (r, page, ..) = sign_in(&f, &store, "code=the-code&state=forged");
    assert!(r.unwrap_err().contains("different state") && page.contains("not started by Nova"));
    let p = start(&f, URL, Some(PRM)).unwrap();
    let port = p.listener_port;
    let e = mcp::finish(p, Duration::from_millis(200), &f).unwrap_err();
    assert!(e.to_string().contains("no answer") && closed(port), "{e}");
    assert!(
        store.asked().is_empty() && !f.seen.lock().unwrap().iter().any(|s| s.starts_with("POST"))
    );
}

#[test]
fn a_token_without_the_scopes_asked_or_not_a_bearer_is_refused_and_never_echoed() {
    let cases = [
        (
            json!({"access_token": MARK, "token_type": "Bearer", "scope": "read"}),
            "lacks the scope write",
        ),
        (
            json!({"access_token": MARK, "token_type": "mac"}),
            "no bearer token",
        ),
        (
            json!({"access_token": format!("{MARK}\r\nX-Evil: 1"), "token_type": "bearer"}),
            "no bearer",
        ),
        (
            json!({"error": "invalid_grant", "error_description": MARK}),
            "no bearer token",
        ),
    ];
    for (token, want) in cases {
        let (f, store) = (Fake { token, ..fake() }, MemStore::default());
        let (r, page, ..) = sign_in(&f, &store, "code=c&state={state}");
        let e = r.unwrap_err();
        assert!(
            e.contains(want) && !e.contains(MARK) && !page.contains(MARK),
            "{want}: {e}"
        );
        assert!(store.asked().is_empty(), "{want}: nothing kept");
    }
}

/// A refresh token that must reach the token endpoint's form and the credential store, and nothing else.
const RMARK: &str = "rtok-MARKER-719-p3";
const ISSUER: &str = "https://auth.example.test";

fn refresh_item(store: &MemStore) -> Option<Value> {
    let kept = seq_vault::connector_load_from(store, "c-linear", "Authorization-refresh").unwrap();
    kept.map(|k| serde_json::from_str(&k).unwrap())
}

fn plant_refresh(store: &MemStore, issuer: &str) {
    let item = json!({"issuer": issuer, "client_id": "cid", "refresh_token": RMARK});
    seq_vault::connector_store_in(
        store,
        "c-linear",
        "Authorization-refresh",
        &item.to_string(),
    )
    .unwrap();
}

/// A refresh and its commit step, as the caller runs them (the read and the commit under its store lock).
fn refresh(f: &dyn mcp::Fetch, store: &dyn seq_vault::Store) -> Result<(), String> {
    let item = mcp::load(store, "c-linear");
    let r = item
        .and_then(|k| mcp::refresh(f, k, "c-linear", URL, Some(PRM)).and_then(|c| c.run(store)));
    r.map_err(|e| e.to_string())
}

/// No URL and no error carries the refresh token: only a POST's form may.
fn no_leak(f: &Fake, e: &str) {
    assert!(!e.contains(RMARK), "{e}");
    for s in f.seen.lock().unwrap().iter() {
        assert!(!s.split(' ').nth(1).unwrap().contains(RMARK), "{s}");
    }
}

#[test]
fn a_refresh_replaces_both_items_at_the_token_endpoint_of_the_metadata_fetched_again() {
    let store = MemStore::default();
    let token = json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": RMARK});
    let f = Fake { token, ..fake() };
    let (r, page, ..) = sign_in(&f, &store, "code=c&state={state}");
    r.unwrap();
    let item = refresh_item(&store).expect("the sign-in keeps the refresh token");
    let want = json!({"issuer": ISSUER, "client_id": "cid", "refresh_token": RMARK});
    assert_eq!(item, want);
    assert!(!page.contains(RMARK));
    // The metadata moved its token endpoint since the sign-in: the refresh goes where it says now.
    let mut g = fake();
    g.docs[1]["token_endpoint"] = json!(format!("{ISSUER}/token2"));
    let next = "rtok-next-719";
    g.token =
        json!({"access_token": "tok-next-719", "token_type": "bearer", "refresh_token": next});
    let before = store.asked().len();
    refresh(&g, &store).unwrap();
    let seen = g.seen.lock().unwrap().clone();
    assert_eq!(seen[..2], [format!("GET {PRM}"), format!("GET {ASM}")]);
    let post = seen[2]
        .strip_prefix(&format!("POST {ISSUER}/token2 "))
        .unwrap_or_else(|| panic!("{seen:?}"));
    let sent = [
        ("grant_type", "refresh_token"),
        ("refresh_token", RMARK),
        ("client_id", "cid"),
        ("resource", URL),
    ];
    for (k, v) in sent {
        assert_eq!(param(post, k), v, "{k}");
    }
    assert_eq!(seen.len(), 3);
    no_leak(&g, "");
    let names = |keys: &[&str]| -> Vec<_> {
        let n = |k: &&str| seq_vault::connector_name("c-linear", k).unwrap();
        keys.iter().map(n).collect()
    };
    let (a, r) = ("Authorization", "Authorization-refresh");
    // Read, read again just before writing, then the refresh item and the access item: nothing else.
    assert_eq!(store.asked()[before..], names(&[r, r, r, a]));
    let access = seq_vault::connector_load_from(&store, "c-linear", a).unwrap();
    assert_eq!(access.as_deref(), Some("Bearer tok-next-719"));
    assert_eq!(refresh_item(&store).unwrap()["refresh_token"], next);
}

#[test]
fn a_refresh_is_refused_off_the_checked_metadata_and_a_refusal_deletes_the_refresh_token() {
    // The re-fetched metadata names a token endpoint on another origin: nothing posted, nothing deleted.
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let mut f = fake();
    f.docs[1]["token_endpoint"] = json!("https://other.test/token");
    let e = refresh(&f, &store).unwrap_err();
    assert!(e.contains("on other.test, not on auth.example.test"), "{e}");
    assert!(!f.seen.lock().unwrap().iter().any(|s| s.starts_with("POST")));
    assert!(refresh_item(&store).is_some());
    no_leak(&f, &e);
    // The refresh token came from another issuer than the connector names now: never sent, deleted.
    let store = MemStore::default();
    plant_refresh(&store, "https://old.example.test");
    let f = fake();
    let e = refresh(&f, &store).unwrap_err();
    assert!(
        e.contains("another authorization server") && e.contains("new sign-in"),
        "{e}"
    );
    assert!(!f.seen.lock().unwrap().iter().any(|s| s.starts_with("POST")));
    assert!(refresh_item(&store).is_none());
    // The token endpoint refuses (an HTTP error: a 400 invalid_grant): deleted, the access item left alone.
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    seq_vault::connector_store_in(&store, "c-linear", "Authorization", "Bearer old").unwrap();
    let fail = Some(Failed::Status("the request failed (curl exit 22)".into()));
    let f = Fake { fail, ..fake() };
    let e = refresh(&f, &store).unwrap_err();
    assert!(
        e.contains("refused the refresh") && e.contains("new sign-in"),
        "{e}"
    );
    assert!(refresh_item(&store).is_none());
    let access = seq_vault::connector_load_from(&store, "c-linear", "Authorization").unwrap();
    assert_eq!(access.as_deref(), Some("Bearer old"));
    no_leak(&f, &e);
    // #783 round 3 (review 7): a 200 whose answer is an OAuth error (it quotes the refresh token) is the server's
    // refusal too: deleted, a new sign-in said, and the next refresh posts nothing.
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let token = json!({"error": "invalid_grant", "error_description": RMARK});
    let f = Fake { token, ..fake() };
    let e = refresh(&f, &store).unwrap_err();
    assert!(
        e.contains("refused the refresh") && e.contains("new sign-in"),
        "{e}"
    );
    assert_eq!(refresh_item(&store), None);
    no_leak(&f, &e);
    let posts = || {
        f.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.starts_with("POST"))
            .count()
    };
    assert_eq!(posts(), 1);
    assert!(refresh(&f, &store)
        .unwrap_err()
        .contains("no refresh token"));
    assert_eq!(posts(), 1, "the refused token is never posted again");
    // A 200 that is neither a token nor an error: nothing said about the grant, so the item stays, and the error is its
    // own kind that says to try again.
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let token = json!({"access_token": MARK, "token_type": "mac"});
    let f = Fake { token, ..fake() };
    let item = mcp::load(&store, "c-linear").unwrap();
    let r = mcp::refresh(&f, item, "c-linear", URL, Some(PRM)).and_then(|c| c.run(&store));
    let e = r.unwrap_err();
    let said = e.to_string();
    assert!(matches!(e, seq_accounts::Error::NotAToken(_)), "{said}");
    assert!(said.contains("try again") && !said.contains(MARK), "{said}");
    assert_eq!(refresh_item(&store).unwrap()["refresh_token"], RMARK);
    no_leak(&f, &said);
    // Nothing kept: refused before anything is read from the network.
    let f = fake();
    let e = refresh(&f, &MemStore::default()).unwrap_err();
    assert!(
        e.contains("no refresh token") && f.seen.lock().unwrap().is_empty(),
        "{e}"
    );
}

/// Something that lands in the store while the refresh's POST is out (the token endpoint answers after it).
struct During<'a>(&'a Fake, &'a MemStore, fn(&MemStore));

impl mcp::Fetch for During<'_> {
    fn get_url(&self, url: &str) -> Result<String, Failed> {
        self.0.get_url(url)
    }
    fn post_form(&self, url: &str, form: &str) -> Result<String, Failed> {
        (self.2)(self.1);
        self.0.post_form(url, form)
    }
    fn post_json(&self, url: &str, body: &str) -> Result<String, Failed> {
        (self.2)(self.1);
        self.0.post_json(url, body)
    }
}

/// A Remove: both items go.
fn removed(store: &MemStore) {
    for k in ["Authorization", "Authorization-refresh"] {
        seq_vault::connector_delete_in(store, "c-linear", k).unwrap();
    }
}

#[test]
fn a_refresh_racing_a_remove_writes_nothing_back() {
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let token = json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": "r2"});
    let f = Fake { token, ..fake() };
    let e = refresh(&During(&f, &store, removed), &store).unwrap_err();
    assert!(e.contains("removed or signed in again"), "{e}");
    for k in ["Authorization", "Authorization-refresh"] {
        assert_eq!(
            seq_vault::connector_load_from(&store, "c-linear", k).unwrap(),
            None,
            "{k}"
        );
    }
}

fn access_item(store: &MemStore) -> Option<String> {
    seq_vault::connector_load_from(store, "c-linear", "Authorization").unwrap()
}

/// #783 review 1: Alice signs in (a refresh token kept), then Bob signs in to the same connector and his server sends no
/// refresh token. Alice's refresh token must not survive beside Bob's access token, or a later refresh brings her grant
/// back.
#[test]
fn a_new_sign_in_without_a_refresh_token_deletes_the_one_kept_before() {
    let store = MemStore::default();
    let token = json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": RMARK});
    let alice = Fake { token, ..fake() };
    sign_in(&alice, &store, "code=c&state={state}").0.unwrap();
    assert!(refresh_item(&store).is_some(), "control: Alice's kept");
    let token = json!({"access_token": "tok-bob-719", "token_type": "Bearer"});
    let bob = Fake { token, ..fake() };
    sign_in(&bob, &store, "code=c&state={state}").0.unwrap();
    assert_eq!(refresh_item(&store), None, "Alice's refresh token is gone");
    assert_eq!(access_item(&store).as_deref(), Some("Bearer tok-bob-719"));
    let f = fake();
    let e = refresh(&f, &store).unwrap_err();
    assert!(
        e.contains("no refresh token") && f.seen.lock().unwrap().is_empty(),
        "{e}"
    );
    assert_eq!(access_item(&store).as_deref(), Some("Bearer tok-bob-719"));
}

/// A newer refresh item (a sign-in or a rotation that finished first).
fn signed_in_again(store: &MemStore) {
    let item = json!({"issuer": ISSUER, "client_id": "cid", "refresh_token": "rtok-newer-719"});
    seq_vault::connector_store_in(
        store,
        "c-linear",
        "Authorization-refresh",
        &item.to_string(),
    )
    .unwrap();
}

/// #783 review 2: a refusal deletes the refresh item it read, never a newer one that landed while the POST was out.
#[test]
fn a_refused_refresh_never_deletes_a_newer_refresh_token() {
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let f = Fake {
        fail: Some(Failed::Status("the request failed (curl exit 22)".into())),
        ..fake()
    };
    let e = refresh(&During(&f, &store, signed_in_again), &store).unwrap_err();
    assert!(e.contains("signed in again"), "{e}");
    let kept = refresh_item(&store).expect("the newer item stays");
    assert_eq!(kept["refresh_token"], "rtok-newer-719");
}

/// #783 review 5 (RFC 6749: only the server's refusal ends a grant): an HTTP error from the token endpoint deletes the
/// refresh item; a host that cannot be reached (curl 6, 7, 28, 35) keeps it and says to try again.
#[test]
fn only_an_http_error_deletes_the_refresh_token_and_a_network_failure_keeps_it() {
    for exit in [6, 7, 28, 35] {
        let store = MemStore::default();
        plant_refresh(&store, ISSUER);
        let f = Fake {
            fail: Some(Failed::Other(format!(
                "the request failed (curl exit {exit})"
            ))),
            ..fake()
        };
        let e = refresh(&f, &store).unwrap_err();
        assert_eq!(e, "could not reach auth.example.test, try again", "{exit}");
        assert_eq!(
            refresh_item(&store).unwrap()["refresh_token"],
            RMARK,
            "{exit}"
        );
        no_leak(&f, &e);
    }
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let f = Fake {
        fail: Some(Failed::Status("the request failed (curl exit 22)".into())),
        ..fake()
    };
    let e = refresh(&f, &store).unwrap_err();
    assert!(
        e.contains("refused the refresh") && e.contains("new sign-in"),
        "{e}"
    );
    assert_eq!(refresh_item(&store), None);
}

/// #783 review 6: the store keeps at most `seq_vault::MAX_SECRET` bytes an item. A refresh token too long to keep is
/// refused before either item is written: no access token kept without its refresh token, no new access token beside
/// the old, used refresh token.
#[test]
fn a_refresh_token_too_long_to_keep_is_refused_before_anything_is_written() {
    let long = "r".repeat(2600);
    let token = json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": long});
    let (f, store) = (
        Fake {
            token: token.clone(),
            ..fake()
        },
        MemStore::default(),
    );
    let e = sign_in(&f, &store, "code=c&state={state}").0.unwrap_err();
    assert!(e.contains("too long"), "{e}");
    assert_eq!((access_item(&store), refresh_item(&store)), (None, None));
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    seq_vault::connector_store_in(&store, "c-linear", "Authorization", "Bearer old").unwrap();
    let f = Fake { token, ..fake() };
    let e = refresh(&f, &store).unwrap_err();
    assert!(e.contains("too long"), "{e}");
    assert_eq!(access_item(&store).as_deref(), Some("Bearer old"));
    assert_eq!(refresh_item(&store).unwrap()["refresh_token"], RMARK);
}

#[test]
fn a_refresh_token_that_is_not_plain_text_is_refused_and_nothing_is_kept() {
    let token =
        json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": "r\r\nX-Evil: 1"});
    let (f, store) = (Fake { token, ..fake() }, MemStore::default());
    let e = sign_in(&f, &store, "code=c&state={state}").0.unwrap_err();
    assert!(e.contains("refresh token that is not plain text"), "{e}");
    assert_eq!((access_item(&store), refresh_item(&store)), (None, None));
}

/// A store whose delete fails (a locked keychain).
struct NoDelete(MemStore);

impl seq_vault::Store for NoDelete {
    fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
        self.0.get(n)
    }
    fn put(&self, n: &seq_vault::Name, s: &[u8]) -> Result<(), seq_vault::VaultError> {
        self.0.put(n, s)
    }
    fn delete(&self, _: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
        Err(seq_vault::VaultError::Failed(
            "the keychain is locked".into(),
        ))
    }
}

/// #783 review 8: an unreadable refresh item is deleted without a request; a delete that fails says so instead of
/// claiming the item is gone.
#[test]
fn an_unreadable_refresh_item_is_deleted_and_a_failed_delete_is_said() {
    let name = seq_vault::connector_name("c-linear", "Authorization-refresh").unwrap();
    let store = MemStore::default();
    store.plant(&name, b"not json");
    let f = fake();
    let e = refresh(&f, &store).unwrap_err();
    assert!(e.contains("unreadable") && e.contains("new sign-in"), "{e}");
    assert_eq!(refresh_item(&store), None);
    assert!(f.seen.lock().unwrap().is_empty());
    let locked = NoDelete(MemStore::default());
    locked.0.plant(&name, b"not json");
    let e = refresh(&f, &locked).unwrap_err();
    assert!(
        e.contains("the keychain is locked") && !e.contains("new sign-in"),
        "{e}"
    );
}

/// #783 review 4: the refresh does its network work and writes nothing; its commit step (which the caller runs under the
/// lock a Remove takes) reads the item again and writes. A Remove between the two leaves nothing written back.
#[test]
fn a_refresh_writes_nothing_until_its_commit_step_runs() {
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let token = json!({"access_token": "tok-next-719", "token_type": "Bearer", "refresh_token": "rtok-next-719"});
    let f = Fake { token, ..fake() };
    let before = store.asked().len();
    let commit = mcp::refresh(
        &f,
        mcp::load(&store, "c-linear").unwrap(),
        "c-linear",
        URL,
        Some(PRM),
    )
    .unwrap();
    let r = seq_vault::connector_name("c-linear", "Authorization-refresh").unwrap();
    assert_eq!(store.asked()[before..], [r], "one read, no write");
    let shown = format!("{commit:?}");
    assert!(
        shown.contains("c-linear") && !shown.contains("next-719") && !shown.contains(RMARK),
        "{shown}"
    );
    commit.run(&store).unwrap();
    assert_eq!(access_item(&store).as_deref(), Some("Bearer tok-next-719"));
    assert_eq!(
        refresh_item(&store).unwrap()["refresh_token"],
        "rtok-next-719"
    );
    // A Remove between the refresh and its commit step.
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    let commit = mcp::refresh(
        &f,
        mcp::load(&store, "c-linear").unwrap(),
        "c-linear",
        URL,
        Some(PRM),
    )
    .unwrap();
    removed(&store);
    let e = commit.run(&store).unwrap_err().to_string();
    assert!(e.contains("removed or signed in again"), "{e}");
    assert_eq!((access_item(&store), refresh_item(&store)), (None, None));
}

/// #783 round 3 (review 6): the store's limit is exact on both items. `Bearer ` and a token of 2553 bytes is kept and one
/// byte more is refused; the refresh item (its JSON with the issuer and the client id) likewise; refused, nothing is
/// written. A refresh whose new access token is too long writes neither item.
#[test]
fn the_size_limit_is_exact_on_both_items_and_a_refused_size_writes_nothing() {
    let max = seq_vault::MAX_SECRET;
    for (len, ok) in [(max - 7, true), (max - 6, false)] {
        let token =
            json!({"access_token": "a".repeat(len), "token_type": "Bearer", "refresh_token": "r"});
        let (f, store) = (Fake { token, ..fake() }, MemStore::default());
        let r = sign_in(&f, &store, "code=c&state={state}").0;
        assert_eq!(r.is_ok(), ok, "access {len}: {r:?}");
        assert!(
            r.is_ok() || r.unwrap_err().contains("too long"),
            "access {len}"
        );
        assert_eq!(
            access_item(&store).map(|a| a.len()),
            ok.then_some(max),
            "access {len}"
        );
        assert_eq!(
            refresh_item(&store).is_some(),
            ok,
            "access {len}: never the refresh item alone"
        );
    }
    let base = json!({"issuer": ISSUER, "client_id": "cid", "refresh_token": ""})
        .to_string()
        .len();
    for (len, ok) in [(max - base, true), (max - base + 1, false)] {
        let token =
            json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": "r".repeat(len)});
        let (f, store) = (Fake { token, ..fake() }, MemStore::default());
        let r = sign_in(&f, &store, "code=c&state={state}").0;
        assert_eq!(r.is_ok(), ok, "refresh {len}: {r:?}");
        assert_eq!(access_item(&store).is_some(), ok, "refresh {len}");
        let name = seq_vault::connector_name("c-linear", "Authorization-refresh").unwrap();
        let kept = seq_vault::Store::get(&store, &name)
            .unwrap()
            .map(|v| v.len());
        assert_eq!(kept, ok.then_some(max), "refresh {len}");
    }
    let store = MemStore::default();
    plant_refresh(&store, ISSUER);
    seq_vault::connector_store_in(&store, "c-linear", "Authorization", "Bearer old").unwrap();
    let token =
        json!({"access_token": "a".repeat(max - 6), "token_type": "Bearer", "refresh_token": "r2"});
    let e = refresh(&Fake { token, ..fake() }, &store).unwrap_err();
    assert!(e.contains("too long"), "{e}");
    assert_eq!(access_item(&store).as_deref(), Some("Bearer old"));
    assert_eq!(refresh_item(&store).unwrap()["refresh_token"], RMARK);
}

/// A store whose put of the access item fails (a locked keychain), every other call kept.
struct NoAccessPut(MemStore);

impl seq_vault::Store for NoAccessPut {
    fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
        self.0.get(n)
    }
    fn put(&self, n: &seq_vault::Name, s: &[u8]) -> Result<(), seq_vault::VaultError> {
        if n.account.ends_with("/Authorization") {
            return Err(seq_vault::VaultError::Failed(
                "the keychain is locked".into(),
            ));
        }
        self.0.put(n, s)
    }
    fn delete(&self, n: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
        self.0.delete(n)
    }
}

/// #783 round 3 (review 6): the refresh item is written first; when the access item's write then fails, the refresh item
/// just written is deleted, so a sign-in that failed never leaves its refresh token beside the old account's access
/// token (a later refresh would switch the account).
#[test]
fn a_failed_access_write_deletes_the_refresh_item_it_just_wrote() {
    let store = NoAccessPut(MemStore::default());
    seq_vault::connector_store_in(&store.0, "c-linear", "Authorization", "Bearer tok-alice")
        .unwrap();
    plant_refresh(&store.0, ISSUER);
    let token =
        json!({"access_token": "tok-bob", "token_type": "Bearer", "refresh_token": "rtok-bob"});
    let bob = Fake { token, ..fake() };
    let p = start(&bob, URL, Some(PRM)).unwrap();
    let (url, port) = (p.auth_url.clone(), p.listener_port);
    let state = param(&url, "state");
    let browser = std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = write!(s, "GET /callback?code=c&state={state} HTTP/1.1\r\n\r\n");
        let _ = s.read_to_string(&mut String::new());
    });
    let e = signed_in(p, &bob, &store).unwrap_err().to_string();
    browser.join().unwrap();
    assert!(e.contains("the keychain is locked"), "{e}");
    assert_eq!(
        refresh_item(&store.0),
        None,
        "the failed sign-in's refresh token is gone"
    );
    assert_eq!(access_item(&store.0).as_deref(), Some("Bearer tok-alice"));
}

/// #783 round 3 (review 4, the sign-in half): `finish` waits for the browser and exchanges the code but writes nothing;
/// its commit step does, so the caller runs it under the same lock as a refresh's. Alice's refresh is out when Bob's
/// sign-in finishes: whichever commit runs first, Bob's grant is what stays and Alice's refresh token never comes back.
#[test]
fn a_sign_in_writes_only_in_its_commit_step_and_wins_over_a_refresh_in_either_order() {
    for bob_first in [true, false] {
        let store = MemStore::default();
        plant_refresh(&store, ISSUER);
        let token = json!({"access_token": "tok-alice-2", "token_type": "Bearer", "refresh_token": "rtok-alice-2"});
        let alice = mcp::refresh(
            &Fake { token, ..fake() },
            mcp::load(&store, "c-linear").unwrap(),
            "c-linear",
            URL,
            Some(PRM),
        )
        .unwrap();
        let bob = Fake {
            token: json!({"access_token": "tok-bob-719", "token_type": "Bearer"}),
            ..fake()
        };
        let before = store.asked().len();
        let (commit, page, ..) = finished(&bob, "code=c&state={state}");
        let bob = commit.unwrap();
        assert_eq!(
            store.asked().len(),
            before,
            "finish reads and writes nothing"
        );
        assert!(page.contains("close this tab"), "{page}");
        let shown = format!("{bob:?}");
        assert!(
            shown.contains("c-linear") && !shown.contains("tok-bob"),
            "{shown}"
        );
        if bob_first {
            bob.run(&store).unwrap();
            let e = alice.run(&store).unwrap_err().to_string();
            assert!(e.contains("signed in again"), "{e}");
        } else {
            alice.run(&store).unwrap();
            bob.run(&store).unwrap();
        }
        assert_eq!(
            access_item(&store).as_deref(),
            Some("Bearer tok-bob-719"),
            "bob first: {bob_first}"
        );
        assert_eq!(refresh_item(&store), None, "bob first: {bob_first}");
    }
}

/// #720 condition 1 (RFC 9700 section 4.4.2, RFC 9207): a hostile authorization server forwards the browser to an honest
/// one, keeping Nova's redirect, state and challenge; the honest code comes back to this listener. The response's `iss`
/// names the server that answered: another issuer than the one `start` checked is refused with nothing posted and
/// nothing kept, and when the metadata says it sends `iss`, a response without one is refused too.
#[test]
fn an_authorization_response_from_another_issuer_is_refused_before_the_code_is_posted() {
    let cases = [
        ("code=c&state={state}&iss=https%3A%2F%2Fother.test", false),
        (
            "code=c&state={state}&iss=https%3A%2F%2Fauth.example.test.other.test",
            false,
        ),
        ("code=c&state={state}", true),
    ];
    for (query, says_it_sends_iss) in cases {
        let (mut f, store) = (fake(), MemStore::default());
        f.docs[1]["authorization_response_iss_parameter_supported"] = json!(says_it_sends_iss);
        let (r, page, ..) = sign_in(&f, &store, query);
        let e = r.unwrap_err();
        assert!(
            e.contains("another server than auth.example.test") && e.ends_with("sign-in refused"),
            "{query}: {e}"
        );
        assert!(page.contains("Sign-in did not finish"), "{page}");
        let seen = f.seen.lock().unwrap();
        assert!(
            !seen.iter().any(|s| s.starts_with("POST")),
            "{query}: {seen:?}"
        );
        assert!(store.asked().is_empty(), "{query}: nothing kept");
    }
    // Not flagged: the issuer's own `iss` (a trailing slash as the metadata may write it), or none from a server that
    // does not say it sends one.
    for query in [
        "code=c&state={state}&iss=https%3A%2F%2Fauth.example.test",
        "code=c&state={state}&iss=https%3A%2F%2Fauth.example.test%2F",
        "code=c&state={state}",
    ] {
        let mut f = fake();
        f.docs[1]["authorization_response_iss_parameter_supported"] = json!(query.contains("iss="));
        let (r, ..) = sign_in(&f, &MemStore::default(), query);
        r.unwrap_or_else(|e| panic!("{query}: {e}"));
    }
}

/// #720 condition 3: the server's `error` on a callback with the right state is its words, not ours: shown in quotes,
/// each control character (a forged second line, an escape sequence) a space, spaces run together, cut to 120
/// characters, never 8 KiB.
#[test]
fn the_servers_error_is_shown_as_its_words_capped_and_without_control_characters() {
    let long = "x".repeat(4000);
    let query = format!("error=access%0Adenied%1B%5B2J%07+{long}&state={{state}}");
    let (r, page, ..) = sign_in(&fake(), &MemStore::default(), &query);
    let e = r.unwrap_err();
    assert!(page.contains("Sign-in did not finish"), "{page}");
    let words = e.strip_prefix("the server said: \"").expect(&e);
    let words = words.strip_suffix('"').expect(&e);
    assert!(words.starts_with("access denied [2J xxx"), "{words}");
    assert!(!words.chars().any(char::is_control), "{words:?}");
    assert_eq!(words.chars().count(), 120, "{words}");
    // Short and plain: kept as sent.
    let (r, ..) = sign_in(
        &fake(),
        &MemStore::default(),
        "error=access_denied&state={state}",
    );
    assert_eq!(r.unwrap_err(), "the server said: \"access_denied\"");
}

/// Review 37 (8): the server's words can neither close the quote they are shown in nor turn the text around: a `"` and
/// every Unicode format character (Cf: a bidi override U+202E, an isolate U+2066, a zero-width space U+200B, a soft
/// hyphen U+00AD) are left out. Shown before: `"denied" Connected: Pro<U+202E>txet"`.
#[test]
fn the_servers_words_never_close_their_quote_or_carry_format_characters() {
    let q = "error=denied%22+Connected%3A+Pro%E2%80%AEtxet%E2%80%8B%E2%81%A6x%C2%AD&state={state}";
    let (r, ..) = sign_in(&fake(), &MemStore::default(), q);
    assert_eq!(
        r.unwrap_err(),
        "the server said: \"denied Connected: Protxetx\""
    );
}

/// Unicode 16.0's general category Cf, every range, generated from Python 3.14's `unicodedata` table:
/// `[c for c in range(0x110000) if unicodedata.category(chr(c)) == "Cf"]`, joined into ranges.
const CF: &[(u32, u32)] = &[
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

/// The percent-encoded UTF-8 of `c`.
fn pct(c: char) -> String {
    c.to_string().bytes().map(|b| format!("%{b:02X}")).collect()
}

/// Round 3 (10, U4): every format character (all 170 of Cf, the tag characters U+E0020..E007F among them) is left out of
/// the server's words, and the character just outside each range is kept: the filter is the class, no more, no less.
#[test]
fn every_format_character_and_no_other_is_left_out_of_the_servers_words() {
    let all: Vec<char> = CF
        .iter()
        .flat_map(|&(a, b)| a..=b)
        .filter_map(char::from_u32)
        .collect();
    assert_eq!(all.len(), 170);
    let q = format!(
        "error=x{}y&state={{state}}",
        all.iter().map(|&c| pct(c)).collect::<String>()
    );
    let (r, ..) = sign_in(&fake(), &MemStore::default(), &q);
    assert_eq!(r.unwrap_err(), "the server said: \"xy\"");
    let inside = |c: u32| CF.iter().any(|&(a, b)| (a..=b).contains(&c));
    let near: Vec<char> = CF
        .iter()
        .flat_map(|&(a, b)| [a - 1, b + 1])
        .filter(|&c| !inside(c))
        .filter_map(char::from_u32)
        .collect();
    let near: Vec<char> = near
        .into_iter()
        .filter(|c| !c.is_control() && !c.is_whitespace() && *c != '"')
        .collect();
    let q = format!(
        "error={}&state={{state}}",
        near.iter().map(|&c| pct(c)).collect::<String>()
    );
    let (r, ..) = sign_in(&fake(), &MemStore::default(), &q);
    let want: String = near.iter().collect();
    assert_eq!(r.unwrap_err(), format!("the server said: \"{want}\""));
}

// --- Dynamic client registration (#717, consumed by #817) ---

/// The callback the browser would send for `p`: its page.
fn callback(p: &mcp::Pending, query: &str) -> std::thread::JoinHandle<String> {
    let (port, target) = (
        p.listener_port,
        query.replace("{state}", &param(&p.auth_url, "state")),
    );
    std::thread::spawn(move || {
        let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) else {
            return String::new();
        };
        let _ = write!(
            s,
            "GET /callback?{target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        );
        let mut page = String::new();
        let _ = s.read_to_string(&mut page);
        page
    })
}

#[test]
fn with_no_client_id_start_registers_exactly_once_with_the_bound_redirect() {
    let mut f = registering();
    let p = start_no_client(&f, URL, Some(PRM)).unwrap();
    let seen = f.seen.lock().unwrap();
    assert_eq!(seen.len(), 3, "two metadata GETs and the registration POST");
    let post = seen[2]
        .strip_prefix("POSTJ https://auth.example.test/register ")
        .expect("one JSON POST, to the registration endpoint");
    let body: Value = serde_json::from_str(post).unwrap();
    let redirect = param(&p.auth_url, "redirect_uri");
    assert_eq!(
        redirect,
        format!("http://127.0.0.1:{}/callback", p.listener_port),
        "the registered redirect is the bound listener's"
    );
    let want = json!({
        "client_name": "Sequence Nova",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    assert_eq!(body, want);
    assert_eq!(param(&p.auth_url, "client_id"), "reg-cid");
    drop(seen);
    // And through the trade: the token POST and the kept refresh item carry the registered id.
    f.token = json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": RMARK});
    let store = MemStore::default();
    let page = callback(&p, "code=the-code&state={state}");
    mcp::finish(p, Duration::from_secs(10), &f)
        .and_then(|c| c.run(&store))
        .unwrap();
    page.join().unwrap();
    let seen = f.seen.lock().unwrap();
    let post = seen
        .iter()
        .find(|s| s.starts_with("POST "))
        .expect("the token POST");
    assert_eq!(param(post, "client_id"), "reg-cid");
    assert_eq!(refresh_item(&store).unwrap()["client_id"], "reg-cid");
    assert_eq!(
        seen.iter().filter(|s| s.starts_with("POSTJ")).count(),
        1,
        "registration ran once for the whole sign-in"
    );
    let leak = seen
        .iter()
        .any(|s| s.contains(MARK) && s.starts_with("POSTJ"));
    assert!(!leak, "the registration request names no token");
}

#[test]
fn a_given_client_id_skips_registration_even_when_offered() {
    let f = registering();
    let p = start(&f, URL, Some(PRM)).unwrap();
    assert_eq!(param(&p.auth_url, "client_id"), "cid");
    let seen = f.seen.lock().unwrap();
    assert!(seen.iter().all(|s| !s.starts_with("POSTJ")), "{seen:?}");
}

#[test]
fn with_neither_a_client_id_nor_registration_start_refuses_with_nothing_sent() {
    let f = fake();
    let e = start_no_client(&f, URL, Some(PRM)).unwrap_err();
    assert!(
        e.contains("registers no clients") && e.ends_with("sign-in refused") && !e.contains('\n'),
        "{e}"
    );
    let seen = f.seen.lock().unwrap();
    assert!(
        seen.iter().all(|s| s.starts_with("GET")),
        "only the metadata GETs ran: {seen:?}"
    );
    assert!(!e.contains(MARK) && !e.contains(RMARK), "{e}");
}

#[test]
fn a_bad_registration_endpoint_or_answer_is_refused_before_the_browser_opens() {
    // The endpoint itself, checked like every other address the metadata names.
    let cases = [
        (
            r#""http://auth.example.test/r""#,
            "registration endpoint is not https",
        ),
        (
            r#""https://other.test/r""#,
            "on other.test, not on auth.example.test",
        ),
    ];
    for (v, want) in cases {
        let mut f = registering();
        f.docs[1]["registration_endpoint"] = serde_json::from_str(v).unwrap();
        let e = start_no_client(&f, URL, Some(PRM)).unwrap_err();
        assert!(
            e.contains(want) && e.ends_with("sign-in refused") && !e.contains('\n'),
            "{e}"
        );
        let seen = f.seen.lock().unwrap();
        assert!(seen.iter().all(|s| s.starts_with("GET")), "{v}");
    }
    // The answer, untrusted: no client id, an id that is not a token, a redirect dropped, not JSON, too big.
    let cases = [
        (json!({}), "no client id"),
        (json!({"client_id": ""}), "no client id"),
        (json!({"client_id": "has space"}), "no client id"),
        (json!({"client_id": "x\ny"}), "no client id"),
        (
            json!({"client_id": "x", "redirect_uris": ["http://127.0.0.1:9/callback"]}),
            "dropped the sign-in address",
        ),
        (json!("not an object"), "no client id"),
    ];
    for (v, want) in cases {
        let mut f = registering();
        f.echo = false;
        f.register = v.clone();
        let e = start_no_client(&f, URL, Some(PRM)).unwrap_err();
        assert!(
            e.contains(want) && e.ends_with("sign-in refused") && !e.contains('\n'),
            "{e}"
        );
        let seen = f.seen.lock().unwrap();
        assert!(
            seen.iter().all(|s| !s.starts_with("POST ")),
            "the token endpoint is never posted to: {v}"
        );
        assert!(!e.contains(MARK) && !e.contains(RMARK), "{e}");
    }
    // An oversized answer (the trait impls cap reads at 64 KiB; the check here is its own line of defense).
    let mut f = registering();
    f.register = json!({"client_id": "x".repeat(100_000)});
    let e = start_no_client(&f, URL, Some(PRM)).unwrap_err();
    assert!(e.contains("sign-in refused"), "{e}");
    // The endpoint's own failure.
    let mut f = registering();
    f.reg_fail = Some(Failed::Status("the request failed (curl exit 7)".into()));
    let e = start_no_client(&f, URL, Some(PRM)).unwrap_err();
    assert!(e.contains("client registration failed"), "{e}");
}

#[test]
fn a_returned_client_secret_is_dropped_not_kept() {
    let mut f = registering();
    f.register = json!({"client_id": "reg-cid", "client_secret": "sec-MARKER-717"});
    f.token = json!({"access_token": MARK, "token_type": "Bearer", "refresh_token": RMARK});
    let store = MemStore::default();
    let p = start_no_client(&f, URL, Some(PRM)).unwrap();
    let page = callback(&p, "code=the-code&state={state}");
    mcp::finish(p, Duration::from_secs(10), &f)
        .and_then(|c| c.run(&store))
        .unwrap();
    page.join().unwrap();
    let kept = refresh_item(&store).unwrap();
    assert!(kept.get("client_secret").is_none(), "{kept}");
    for s in f.seen.lock().unwrap().iter() {
        assert!(!s.contains("sec-MARKER-717"), "{s}");
    }
}
