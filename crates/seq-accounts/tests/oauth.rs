//! Browser sign-in (T46): start binds a loopback port and builds a PKCE URL; finish takes the one GET back, checks the
//! state, exchanges the code through a fake and keeps the key in an in-memory store. No real host, no real browser.
use seq_accounts::oauth::{self, Support, TokenExchange};
use seq_accounts::*;
use sequence_core::sync::Mutex;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn open(tag: &str) -> Accounts {
    let d = std::env::temp_dir().join(format!("seqa-oauth-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    Accounts::open(d.join("data"), d.join("home"))
        .unwrap()
        .with_store(Box::new(seq_vault::MemStore::default()))
}

/// The provider's token endpoint, faked: records what it was sent and answers with a key.
#[derive(Default)]
struct Fake(Mutex<Vec<(String, serde_json::Value)>>);
impl TokenExchange for Fake {
    fn post_json(
        &self,
        url: &str,
        body: &serde_json::Value,
    ) -> std::result::Result<String, String> {
        self.0.lock().unwrap().push((url.into(), body.clone()));
        Ok(r#"{"key":"sk-or-from-browser"}"#.into())
    }
}

/// The browser coming back: one GET on the port, and the page it got.
fn browser_get(port: u16, target: &str) -> std::thread::JoinHandle<String> {
    let target = target.to_string();
    std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").unwrap();
        let mut page = String::new();
        let _ = s.read_to_string(&mut page);
        page
    })
}

/// The caller's account-creation step: these tests keep the result as a stored custom provider, as before #557.
fn keep(db: &Accounts, name: &str, base: &str, key: Option<&str>) -> Result<Account> {
    db.add_custom(
        name,
        base,
        "Browser sign-in",
        key.map(|k| k.to_string().into()),
    )
}

fn query(url: &str, key: &str) -> Option<String> {
    url.split_once('?')?
        .1
        .split('&')
        .find_map(|p| p.strip_prefix(&format!("{key}=")).map(str::to_string))
}

#[test]
fn start_binds_a_loopback_port_and_the_url_carries_state_and_an_s256_challenge() {
    let p = oauth::start("custom_openrouter").unwrap();
    assert!(p.listener_port > 0);
    assert!(
        TcpStream::connect(("127.0.0.1", p.listener_port)).is_ok(),
        "the port is bound on 127.0.0.1"
    );
    assert!(p.auth_url.starts_with("https://openrouter.ai/auth?"));
    assert_eq!(
        query(&p.auth_url, "state").as_deref(),
        Some(p.state.as_str())
    );
    assert_eq!(
        query(&p.auth_url, "code_challenge_method").as_deref(),
        Some("S256")
    );
    let c = query(&p.auth_url, "code_challenge").unwrap();
    assert_eq!(c.len(), 43, "a SHA-256 in unpadded base64url");
    let cb = query(&p.auth_url, "callback_url").unwrap();
    assert!(cb.starts_with(&format!(
        "http%3A%2F%2Flocalhost%3A{}%2Fcallback%2F",
        p.listener_port
    )));
    assert!(
        !format!("{p:?}").contains("verifier"),
        "Debug leaves the verifier out"
    );
    let q = oauth::start("custom_openrouter").unwrap();
    assert_ne!(p.state, q.state, "a new state each time");
    assert_ne!(p.listener_port, q.listener_port);
    // RFC 7636 appendix B.
    assert_eq!(
        oauth::challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

#[test]
fn the_table_names_every_provider_and_refuses_an_unsupported_one_with_its_reason() {
    for p in ["claude", "codex", "gemini", "grok", "custom_openrouter"] {
        assert!(oauth::row(p).is_some(), "{p} is in OAUTH");
    }
    for p in ["claude", "codex", "gemini", "grok"] {
        assert!(!oauth::supported(p), "{p}");
        let Some(Support::Unsupported(why)) = oauth::row(p).map(|r| r.support) else {
            panic!("{p} has a reason")
        };
        assert_eq!(oauth::start(p).unwrap_err().to_string(), why);
    }
    assert!(oauth::supported("custom_openrouter"));
    assert!(oauth::start("nobody").is_err());
}

#[test]
fn finish_takes_the_browsers_get_exchanges_the_code_and_keeps_the_key_in_the_store() {
    let s = open("finish");
    let p = oauth::start("custom_openrouter").unwrap();
    let browser = browser_get(
        p.listener_port,
        &format!("/callback/{}?code=abc%2D123", p.state),
    );
    let fake = Fake::default();
    let a = oauth::finish(p, Duration::from_secs(10), &fake, &s, &keep).unwrap();
    let page = browser.join().unwrap();
    assert!(page.starts_with("HTTP/1.1 200"));
    assert!(page.contains(oauth::CLOSE_PAGE));
    assert!(
        !page.contains("sk-or-from-browser"),
        "the key never reaches the page"
    );
    assert_eq!(a.provider, "custom_openrouter");
    assert_eq!(a.provider_name.as_deref(), Some("OpenRouter"));
    assert_eq!(a.base_url.as_deref(), Some("https://openrouter.ai/api/v1"));
    assert_eq!(
        s.endpoint_key(&a.id).as_ref().map(|k| k.expose()),
        Some("sk-or-from-browser")
    );
    let sent = fake.0.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "https://openrouter.ai/api/v1/auth/keys");
    assert_eq!(sent[0].1["code"], "abc-123");
    assert_eq!(sent[0].1["code_challenge_method"], "S256");
    let v = sent[0].1["code_verifier"].as_str().unwrap();
    assert!(v.len() >= 43, "a verifier of RFC 7636 length");
}

#[test]
fn a_wrong_state_is_refused_and_nothing_is_exchanged_or_kept() {
    let s = open("state");
    let p = oauth::start("custom_openrouter").unwrap();
    let browser = browser_get(p.listener_port, "/callback/not-the-state?code=abc");
    let fake = Fake::default();
    let e = oauth::finish(p, Duration::from_secs(10), &fake, &s, &keep).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the browser came back with a different state; sign-in refused"
    );
    assert!(browser.join().unwrap().starts_with("HTTP/1.1 400"));
    assert!(fake.0.lock().unwrap().is_empty());
    assert!(s.list().unwrap().is_empty());
}

#[test]
fn a_stray_request_is_answered_and_the_wait_goes_on_until_the_timeout_refuses_in_one_line() {
    let s = open("timeout");
    let p = oauth::start("custom_openrouter").unwrap();
    let favicon = browser_get(p.listener_port, "/favicon.ico");
    let e = oauth::finish(p, Duration::from_millis(300), &Fake::default(), &s, &keep).unwrap_err();
    assert!(favicon.join().unwrap().starts_with("HTTP/1.1 404"));
    let line = e.to_string();
    assert_eq!(
        line,
        "no answer from the browser in 300 ms; sign-in refused"
    );
    assert!(!line.contains('\n'));
}

#[test]
fn a_cancel_stops_the_wait() {
    let s = open("cancel");
    let p = oauth::start("custom_openrouter").unwrap();
    p.canceller()
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let e = oauth::finish(p, Duration::from_secs(60), &Fake::default(), &s, &keep).unwrap_err();
    assert_eq!(e.to_string(), "sign-in cancelled");
}

#[test]
fn the_opener_hands_the_url_to_the_platform_without_running_it() {
    let c = oauth::open_command("https://openrouter.ai/auth?x=1");
    let args: Vec<String> = c
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        args.last().map(String::as_str),
        Some("https://openrouter.ai/auth?x=1")
    );
}
