//! Nova's own Google sign-in for Gmail and Calendar (#1051 slice 3) against a fake token endpoint on 127.0.0.1: a real
//! socket that checks the code and the PKCE verifier, so no network is used. The tokens go only to the credential store
//! (a `MemStore` here), and never into an error, a Debug, a log or an environment dump.
use seq_accounts::oauth::challenge;
use seq_accounts::oauth::google::{self, Client, Endpoints};
use seq_accounts::oauth::mcp::{Failed, Fetch};
use seq_vault::MemStore;
use sequence_core::accounts::GOOGLE_TOKEN_VAR;
use sequence_core::connectors::OAUTH_REFRESH_KEY;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const ACCESS: &str = "ya29-MARKER-1051-access";
const RENEWED: &str = "ya29-MARKER-1051-renewed";
const REFRESH: &str = "rt-MARKER-1051-refresh";
const SECRET: &str = "cs-MARKER-1051-secret";
const CODE: &str = "code-MARKER-1051";
const CLIENT: &str = "1051-client.apps.example.test";
const ID: &str = "c-gmail";
const MARKERS: [&str; 5] = [ACCESS, RENEWED, REFRESH, SECRET, CODE];

/// One HTTP request's body: headers up to the blank line, then `Content-Length` bytes.
fn body_of(s: &mut TcpStream) -> String {
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut buf = Vec::new();
    let mut b = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
        buf.push(b[0]);
    }
    let head = String::from_utf8_lossy(&buf).to_ascii_lowercase();
    let len = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).unwrap();
    String::from_utf8(body).unwrap()
}

/// The fake token endpoint: a listener on 127.0.0.1 that answers each of `n` POSTs with `answer(form)` and records the
/// forms it got.
struct Endpoint {
    url: String,
    forms: Arc<Mutex<Vec<String>>>,
}

fn endpoint(
    n: usize,
    answer: impl Fn(&str) -> (u16, String) + Send + 'static,
) -> (Endpoint, Endpoints) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}/token", l.local_addr().unwrap().port());
    let forms: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = forms.clone();
    std::thread::spawn(move || {
        for _ in 0..n {
            let Ok((mut s, _)) = l.accept() else { return };
            let form = body_of(&mut s);
            let (status, body) = answer(&form);
            seen.lock().unwrap().push(form);
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let at = Endpoints {
        authorize: "https://accounts.example.test/o/oauth2/v2/auth".into(),
        token: url.clone(),
    };
    (Endpoint { url, forms }, at)
}

/// Plain HTTP to the fake endpoint (the real one is curl, https only): a 400 or 401 is the server's refusal.
struct Http;

impl Fetch for Http {
    fn get_url(&self, _: &str) -> Result<String, Failed> {
        Err(Failed::Other("no GET in a Google sign-in".into()))
    }
    fn post_form(&self, url: &str, form: &str) -> Result<String, Failed> {
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap());
        let mut s = TcpStream::connect(host).map_err(|e| Failed::Other(e.to_string()))?;
        write!(
            s,
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{form}",
            form.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let status = &out[9..12];
        let body = out.split_once("\r\n\r\n").unwrap().1.to_string();
        match status {
            "200" => Ok(body),
            "400" | "401" => Err(Failed::Status(format!("HTTP {status}"))),
            _ => Err(Failed::Other(format!("HTTP {status}"))),
        }
    }
    fn post_json(&self, _: &str, _: &str) -> Result<String, Failed> {
        Err(Failed::Other("no registration in a Google sign-in".into()))
    }
}

/// `k`'s value in a query or form, as sent (percent-encoded).
fn param(s: &str, k: &str) -> String {
    let q = s.split_once('?').map_or(s, |(_, q)| q);
    let pre = format!("{k}=");
    q.split('&')
        .find_map(|p| p.strip_prefix(&pre))
        .unwrap_or_default()
        .to_string()
}

fn client() -> Client {
    Client {
        id: CLIENT.into(),
        secret: Some(SECRET.into()),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn tokens(access: &str, refresh: Option<&str>) -> String {
    let mut v = json!({"access_token": access, "token_type": "Bearer", "expires_in": 3599,
        "scope": google::GMAIL_READ});
    if let Some(r) = refresh {
        v["refresh_token"] = r.into();
    }
    v.to_string()
}

/// The browser's one GET back to the loopback redirect, with `query`.
fn browser(port: u16, query: String) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            s,
            "GET /callback?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        )
        .unwrap();
        let mut page = String::new();
        let _ = s.read_to_string(&mut page);
        for m in MARKERS {
            assert!(!page.contains(m), "the browser's page carried {m}");
        }
    })
}

/// A whole sign-in: start, the browser comes back with the code, and finish exchanges it at the fake endpoint. The
/// endpoint answers `ok` only to a form with the code, this client, the same redirect and a verifier whose S256 is the
/// authorize URL's challenge (`wrong`: it expects another verifier's); anything else gets a refusal that echoes the
/// form. The forms it got come back too.
fn sign_in(store: &MemStore, ok: String, wrong: bool) -> (Result<(), String>, Vec<String>, String) {
    let expect: Arc<Mutex<(String, String)>> = Arc::default();
    let e = expect.clone();
    let (ep, at) = endpoint(1, move |form| {
        let (ch, redirect) = e.lock().unwrap().clone();
        let pkce = challenge(&param(form, "code_verifier")) == ch;
        let good = param(form, "grant_type") == "authorization_code"
            && param(form, "code") == CODE
            && param(form, "client_id") == CLIENT
            && param(form, "client_secret") == SECRET
            && param(form, "redirect_uri") == redirect;
        if pkce && good {
            (200, ok.clone())
        } else {
            (
                400,
                json!({"error": "invalid_grant", "echo": form}).to_string(),
            )
        }
    });
    let p = google::start(&at, client(), ID, &[google::GMAIL_READ]).unwrap();
    let url = p.auth_url.clone();
    let ch = if wrong {
        challenge("another verifier")
    } else {
        param(&url, "code_challenge")
    };
    *expect.lock().unwrap() = (ch, param(&url, "redirect_uri"));
    let state = param(&url, "state");
    let b = browser(p.listener_port, format!("state={state}&code={CODE}"));
    let r = google::finish(p, Duration::from_secs(5), &Http, store).map_err(|e| e.to_string());
    b.join().unwrap();
    let forms = ep.forms.lock().unwrap().clone();
    (r, forms, url)
}

fn kept(store: &MemStore) -> (Option<String>, Option<Value>) {
    let load = |k| seq_vault::connector_load_from(store, ID, k).unwrap();
    let item = load(OAUTH_REFRESH_KEY).map(|i| serde_json::from_str(&i).unwrap());
    (load(GOOGLE_TOKEN_VAR), item)
}

/// Plants a sign-in that ends at `expires_at`.
fn plant(store: &MemStore, expires_at: u64) {
    let item = json!({"client_id": CLIENT, "client_secret": SECRET, "refresh_token": REFRESH,
        "expires_at": expires_at});
    seq_vault::connector_store_in(store, ID, OAUTH_REFRESH_KEY, &item.to_string()).unwrap();
    seq_vault::connector_store_in(store, ID, GOOGLE_TOKEN_VAR, ACCESS).unwrap();
}

fn no_marker(what: &str, text: &str) {
    for m in MARKERS {
        assert!(!text.contains(m), "{what} carried {m}: {text}");
    }
}

/// Gate 1, sign-in: the authorize URL is Google's loopback PKCE request (S256, offline, read-only scope, this client,
/// never the secret); the code goes to the token endpoint with the verifier whose S256 it checked; the access token is
/// kept under the server's variable and the refresh token beside it, both in the credential store only.
#[test]
fn a_sign_in_sends_the_code_with_its_pkce_verifier_and_keeps_both_tokens_in_the_store() {
    let store = MemStore::default();
    let before = now();
    let (r, forms, url) = sign_in(&store, tokens(ACCESS, Some(REFRESH)), false);
    r.unwrap();
    assert!(
        url.starts_with("https://accounts.example.test/o/oauth2/v2/auth?"),
        "{url}"
    );
    for (k, v) in [
        ("response_type", "code"),
        ("client_id", CLIENT),
        ("code_challenge_method", "S256"),
        ("access_type", "offline"),
    ] {
        assert_eq!(param(&url, k), v, "{k} in {url}");
    }
    assert!(param(&url, "scope").contains("gmail.readonly"), "{url}");
    assert!(
        param(&url, "redirect_uri").starts_with("http%3A%2F%2F127.0.0.1%3A"),
        "{url}"
    );
    no_marker("the authorize URL", &url);
    assert_eq!(forms.len(), 1, "one exchange: {forms:?}");
    let (access, item) = kept(&store);
    assert_eq!(access.as_deref(), Some(ACCESS));
    let item = item.unwrap();
    assert_eq!(item["refresh_token"], REFRESH);
    assert_eq!(item["client_id"], CLIENT);
    let at = item["expires_at"].as_u64().unwrap();
    assert!((before + 3599..=now() + 3599).contains(&at), "{item}");
    // Only this connector's two items were touched.
    for n in store.asked() {
        assert!(
            n.account == format!("{ID}/{GOOGLE_TOKEN_VAR}")
                || n.account == format!("{ID}/{OAUTH_REFRESH_KEY}"),
            "{n:?}"
        );
    }
}

/// Gate 1, the PKCE check: a verifier whose S256 is not the challenge Google was shown is refused at the token
/// endpoint, and nothing is kept.
#[test]
fn a_verifier_that_does_not_match_the_challenge_is_refused_and_nothing_is_kept() {
    let store = MemStore::default();
    let (r, forms, _) = sign_in(&store, tokens(ACCESS, Some(REFRESH)), true);
    let e = r.unwrap_err();
    assert!(e.contains("token exchange failed"), "{e}");
    assert_eq!(forms.len(), 1);
    assert_eq!(kept(&store), (None, None));
    no_marker("the error", &e);
}

/// Without a refresh token the sign-in could not outlive its hour: refused, nothing kept.
#[test]
fn a_sign_in_without_a_refresh_token_is_refused_and_nothing_is_kept() {
    let store = MemStore::default();
    let e = sign_in(&store, tokens(ACCESS, None), false).0.unwrap_err();
    assert!(e.contains("no refresh token"), "{e}");
    assert_eq!(kept(&store), (None, None));
    no_marker("the error", &e);
}

/// Gate 1, refresh: with more than the margin left the kept token is used and nothing is posted; nearer the end the
/// refresh token is traded at the token endpoint (with this client and its secret), the new token kept, and the refresh
/// token kept when Google sends none back.
#[test]
fn a_token_near_its_end_is_refreshed_and_kept_and_one_with_time_left_is_used_as_is() {
    let store = MemStore::default();
    let t = 1_000_000;
    plant(&store, t + google::MARGIN_SECS + 1);
    let (ep, at) = endpoint(1, |form| {
        let good = param(form, "grant_type") == "refresh_token"
            && param(form, "refresh_token") == REFRESH
            && param(form, "client_id") == CLIENT
            && param(form, "client_secret") == SECRET;
        if good {
            (200, tokens(RENEWED, None))
        } else {
            (400, json!({"error": "invalid_grant"}).to_string())
        }
    });
    assert!(
        !google::fresh(&Http, &at, &store, ID, t).unwrap(),
        "time left: kept as is"
    );
    assert_eq!(kept(&store).0.as_deref(), Some(ACCESS));
    assert!(
        ep.forms.lock().unwrap().is_empty(),
        "nothing posted while the token has time left"
    );
    let later = t + 2;
    assert!(
        google::fresh(&Http, &at, &store, ID, later).unwrap(),
        "renewed: the server restarts"
    );
    assert_eq!(ep.forms.lock().unwrap().len(), 1);
    let (access, item) = kept(&store);
    assert_eq!(access.as_deref(), Some(RENEWED));
    let item = item.unwrap();
    assert_eq!(
        item["refresh_token"], REFRESH,
        "Google sent none: the old one stays"
    );
    assert_eq!(item["expires_at"], later + 3599);
    let _ = ep.url;
}

/// Google's refusal (400) ends the sign-in: both items deleted, "sign in again". A token endpoint that cannot be reached
/// keeps both, "try again".
#[test]
fn a_refused_refresh_deletes_the_sign_in_and_an_unreachable_endpoint_keeps_it() {
    let store = MemStore::default();
    plant(&store, 0);
    let (_ep, at) = endpoint(1, |_| {
        (
            400,
            json!({"error": "invalid_grant", "echo": REFRESH}).to_string(),
        )
    });
    let e = google::fresh(&Http, &at, &store, ID, 10)
        .unwrap_err()
        .to_string();
    assert!(e.contains("sign in to Google again"), "{e}");
    assert_eq!(kept(&store), (None, None));
    no_marker("the error", &e);

    plant(&store, 0);
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let gone = Endpoints {
        authorize: String::new(),
        token: format!("http://127.0.0.1:{port}/token"),
    };
    let e = google::fresh(&Http, &gone, &store, ID, 10)
        .unwrap_err()
        .to_string();
    assert!(e.contains("could not reach Google"), "{e}");
    assert_eq!(
        kept(&store).0.as_deref(),
        Some(ACCESS),
        "a network failure keeps the sign-in"
    );
}

/// A Remove landing while the refresh is out wins: nothing is written back.
#[test]
fn a_refresh_racing_a_remove_writes_nothing_back() {
    let store = Arc::new(MemStore::default());
    plant(&store, 0);
    let s = store.clone();
    let (_ep, at) = endpoint(1, move |_| {
        seq_vault::connector_delete_in(&*s, ID, OAUTH_REFRESH_KEY).unwrap();
        seq_vault::connector_delete_in(&*s, ID, GOOGLE_TOKEN_VAR).unwrap();
        (200, tokens(RENEWED, Some("rt-other")))
    });
    let e = google::fresh(&Http, &at, &*store, ID, 10)
        .unwrap_err()
        .to_string();
    assert!(e.contains("removed or signed in again"), "{e}");
    assert_eq!(kept(&store), (None, None));
}

/// Gate 3, the token-echo scrub: a token endpoint that echoes every token and secret into its answers (a refusal, a 200
/// that is not a token, an error answer) never gets one into an error; no Debug shows one; the environment dump of an
/// account run shows the Google variable's value as kept, never the token; and the module has no way to log.
#[test]
fn a_token_never_reaches_an_error_a_debug_a_log_or_the_env_dump() {
    let echo = MARKERS.join(" ");
    // Sign-in: a 200 that is not a bearer token, then a refusal, each carrying every marker.
    for answer in [
        (
            200,
            json!({"token_type": "mac", "access_token": ACCESS, "said": echo}).to_string(),
        ),
        (200, format!("not json {echo}")),
    ] {
        let store = MemStore::default();
        let a = answer.clone();
        let (r, _, _) = {
            let (ep, at) = endpoint(1, move |_| a.clone());
            let p = google::start(&at, client(), ID, &[google::GMAIL_READ]).unwrap();
            no_marker("Pending's Debug", &format!("{p:?}"));
            let state = param(&p.auth_url, "state");
            let b = browser(p.listener_port, format!("state={state}&code={CODE}"));
            let r =
                google::finish(p, Duration::from_secs(5), &Http, &store).map_err(|e| e.to_string());
            b.join().unwrap();
            (r, ep, ())
        };
        no_marker("the sign-in's error", &r.unwrap_err());
        assert_eq!(kept(&store), (None, None));
    }
    // Refresh: an error answer with a 200, a refusal, and a 200 that is not a token, each echoing.
    for answer in [
        (
            200,
            json!({"error": "invalid_grant", "said": echo}).to_string(),
        ),
        (401, echo.clone()),
        (200, format!("{{\"said\": \"{echo}\"}}")),
    ] {
        let store = MemStore::default();
        plant(&store, 0);
        let (_ep, at) = endpoint(1, move |_| answer.clone());
        let e = google::fresh(&Http, &at, &store, ID, 10).unwrap_err();
        no_marker("the refresh's error", &e.to_string());
        no_marker("the refresh's error Debug", &format!("{e:?}"));
    }
    no_marker("Client's Debug", &format!("{:?}", client()));
    // The env dump: the variable is a secret one, so no other server inherits it (`spawn_server` strips it,
    // crates/daemon/tests/connector_run.rs checks every one) and an account's dump shows it as kept.
    assert!(seq_accounts::SECRET_VARS.contains(&GOOGLE_TOKEN_VAR));
    // The log: the module writes nothing anywhere a person or a log can read.
    let src = include_str!("../src/oauth/google.rs");
    for bad in [
        "println!",
        "eprintln!",
        "print!",
        "dbg!",
        "log::",
        "tracing::",
        "std::fs",
        "File::",
    ] {
        assert!(!src.contains(bad), "google.rs uses {bad}");
    }
}
