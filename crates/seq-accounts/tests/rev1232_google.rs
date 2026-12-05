//! Reviewer tests for PR #1232 (#1051 slice 3), written from the review lenses before reading the builder's tests.
//! Everything is local: an in-process fake token endpoint (the `Fetch` trait) and a fake browser on 127.0.0.1.
use seq_accounts::oauth::challenge;
use seq_accounts::oauth::google::{finish, fresh, start, Client, Endpoints};
use seq_accounts::oauth::mcp::{Failed, Fetch};
use seq_vault::{connector_load_from, connector_store_in, MemStore};
use sequence_core::accounts::GOOGLE_TOKEN_VAR;
use sequence_core::connectors::OAUTH_REFRESH_KEY;
use sequence_core::sync::Mutex;
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::time::{Duration, Instant};

const ID: &str = "c-gmail";
const SECRET: &str = "csecret-rev1232";
const TOKEN_EP: &str = "https://token.fake.test/token";

type Answer = Box<dyn Fn(&str) -> Result<String, Failed> + Send + Sync>;

struct Fake {
    posts: Mutex<Vec<(String, String)>>,
    answer: Answer,
}

impl Fake {
    fn new(answer: impl Fn(&str) -> Result<String, Failed> + Send + Sync + 'static) -> Self {
        Fake {
            posts: Mutex::new(vec![]),
            answer: Box::new(answer),
        }
    }
    fn posts(&self) -> Vec<(String, String)> {
        self.posts.lock().unwrap().clone()
    }
}

impl Fetch for Fake {
    fn get_url(&self, _url: &str) -> Result<String, Failed> {
        panic!("the Google flow must not GET anything (no discovery)");
    }
    fn post_form(&self, url: &str, form: &str) -> Result<String, Failed> {
        self.posts.lock().unwrap().push((url.into(), form.into()));
        (self.answer)(form)
    }
    fn post_json(&self, _: &str, _: &str) -> Result<String, Failed> {
        panic!("the Google flow has no client registration")
    }
}

fn ep() -> Endpoints {
    Endpoints {
        authorize: "https://auth.fake.test/authorize".into(),
        token: TOKEN_EP.into(),
    }
}

fn client() -> Client {
    Client {
        id: "cid-rev1232.apps.googleusercontent.com".into(),
        secret: Some(SECRET.into()),
    }
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap();
            o.push(h);
            i += 3;
        } else {
            o.push(if b[i] == b'+' { b' ' } else { b[i] });
            i += 1;
        }
    }
    String::from_utf8(o).unwrap()
}

/// Every value of `key` in a query or form string (the part after `?` when there is one).
fn param(s: &str, key: &str) -> Vec<String> {
    let q = s.split_once('?').map_or(s, |(_, q)| q);
    q.split('&')
        .filter_map(|p| p.split_once('='))
        .filter(|(k, _)| *k == key)
        .map(|(_, v)| pct_decode(v))
        .collect()
}

fn one(s: &str, key: &str) -> String {
    let v = param(s, key);
    assert_eq!(v.len(), 1, "{key} appears {} times", v.len());
    v[0].clone()
}

/// A browser coming back to `port` with request target `target`: the whole HTTP answer it got.
fn browse(port: u16, target: String) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(s, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    })
}

fn kept(store: &MemStore, key: &str) -> Option<String> {
    connector_load_from(store, ID, key).unwrap()
}

fn good_answer(access: &str, refresh: Option<&str>) -> String {
    let mut v =
        serde_json::json!({"access_token": access, "token_type": "Bearer", "expires_in": 3599});
    if let Some(r) = refresh {
        v["refresh_token"] = r.into();
    }
    v.to_string()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Lens 1: PKCE S256 with a fresh verifier per sign-in; the redirect_uri is exact and the same at both ends; the
/// verifier sent at the exchange hashes to the challenge in the authorize URL.
#[test]
fn rev_pkce_s256_fresh_verifier_and_exact_redirect() {
    let p1 = start(&ep(), client(), ID, &["scope-a", "scope-b"]).unwrap();
    let p2 = start(&ep(), client(), ID, &["scope-a"]).unwrap();
    let (u1, u2) = (p1.auth_url.clone(), p2.auth_url.clone());
    assert!(u1.starts_with("https://auth.fake.test/authorize?"), "{u1}");
    assert_eq!(one(&u1, "code_challenge_method"), "S256");
    assert_eq!(one(&u1, "response_type"), "code");
    assert_eq!(one(&u1, "access_type"), "offline");
    assert_eq!(one(&u1, "scope"), "scope-a scope-b");
    assert_ne!(
        one(&u1, "code_challenge"),
        one(&u2, "code_challenge"),
        "a fresh verifier per sign-in"
    );
    assert_ne!(
        one(&u1, "state"),
        one(&u2, "state"),
        "a fresh state per sign-in"
    );
    assert!(one(&u1, "state").len() >= 22, "state has at least 128 bits");
    assert_ne!(p1.listener_port, p2.listener_port);
    assert_ne!(p1.listener_port, 0);
    let redirect = format!("http://127.0.0.1:{}/callback", p1.listener_port);
    assert_eq!(one(&u1, "redirect_uri"), redirect, "the redirect is exact");
    // No secret in the authorize URL.
    assert!(!u1.contains(SECRET), "{u1}");
    assert!(param(&u1, "client_secret").is_empty());

    let fake = Fake::new(|_| Ok(good_answer("at-rev1232-1", Some("rt-rev1232-1"))));
    let store = MemStore::default();
    let state = one(&u1, "state");
    let b = browse(
        p1.listener_port,
        format!("/callback?state={state}&code=code-rev1232-1&scope=x"),
    );
    finish(p1, Duration::from_secs(10), &fake, &store).unwrap();
    let page = b.join().unwrap();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    let posts = fake.posts();
    assert_eq!(posts.len(), 1);
    let (url, form) = &posts[0];
    assert_eq!(url, TOKEN_EP);
    assert_eq!(one(form, "grant_type"), "authorization_code");
    assert_eq!(one(form, "code"), "code-rev1232-1");
    assert_eq!(
        one(form, "redirect_uri"),
        redirect,
        "the exchange names the exact redirect"
    );
    assert_eq!(one(form, "client_id"), client().id);
    assert_eq!(one(form, "client_secret"), SECRET);
    let verifier = one(form, "code_verifier");
    assert!(
        (43..=128).contains(&verifier.len()),
        "RFC 7636 verifier length: {}",
        verifier.len()
    );
    assert_eq!(
        challenge(&verifier),
        one(&u1, "code_challenge"),
        "S256(verifier) is the challenge"
    );
    assert_ne!(challenge(&verifier), one(&u2, "code_challenge"));
    assert_eq!(
        kept(&store, GOOGLE_TOKEN_VAR).as_deref(),
        Some("at-rev1232-1")
    );
    let item: serde_json::Value =
        serde_json::from_str(&kept(&store, OAUTH_REFRESH_KEY).unwrap()).unwrap();
    assert_eq!(item["refresh_token"], "rt-rev1232-1");
    // The item never holds the access token or the verifier.
    let raw = kept(&store, OAUTH_REFRESH_KEY).unwrap();
    assert!(
        !raw.contains("at-rev1232-1") && !raw.contains(&verifier),
        "{raw}"
    );
    drop(p2);
}

/// Lens 1: a CSRF attempt (wrong state, no state, state from another sign-in) is refused before any exchange, and
/// nothing is kept.
#[test]
fn rev_wrong_or_missing_state_is_refused_before_any_exchange() {
    let other = start(&ep(), client(), ID, &["s"]).unwrap();
    let other_state = one(&other.auth_url, "state");
    for target in [
        "/callback?state=attacker&code=code-csrf".to_string(),
        "/callback?code=code-csrf".to_string(),
        format!("/callback?state={other_state}&code=code-csrf"),
        "/callback/attacker?code=code-csrf".to_string(),
    ] {
        let p = start(&ep(), client(), ID, &["s"]).unwrap();
        let fake = Fake::new(|_| Ok(good_answer("at-csrf", Some("rt-csrf"))));
        let store = MemStore::default();
        let b = browse(p.listener_port, target.clone());
        let e = finish(p, Duration::from_secs(10), &fake, &store).unwrap_err();
        let page = b.join().unwrap();
        assert!(e.to_string().contains("state"), "{target}: {e}");
        assert!(!e.to_string().contains("code-csrf"), "{target}: {e}");
        assert!(page.starts_with("HTTP/1.1 400"), "{target}: {page}");
        assert!(
            fake.posts().is_empty(),
            "{target}: no exchange after a wrong state"
        );
        assert_eq!(kept(&store, GOOGLE_TOKEN_VAR), None, "{target}");
        assert_eq!(kept(&store, OAUTH_REFRESH_KEY), None, "{target}");
    }
    drop(other);
}

/// The address this machine would send from (no packet is sent: a UDP connect only picks a route).
fn outbound_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip())
}

/// Lens 1: the listener is on 127.0.0.1 only (not the LAN address, not ::1), on an ephemeral port; it takes one
/// redirect and is closed after it; with no browser it times out, and a cancel stops it.
#[test]
fn rev_listener_is_loopback_only_ephemeral_single_use_and_times_out() {
    let p = start(&ep(), client(), ID, &["s"]).unwrap();
    let port = p.listener_port;
    assert!(port >= 1024, "an ephemeral port: {port}");
    if let Some(ip) = outbound_ip().filter(|ip| !ip.is_loopback() && !ip.is_unspecified()) {
        let r = TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(500));
        assert!(r.is_err(), "the listener answered on {ip}:{port}");
    }
    let v6 = TcpStream::connect_timeout(
        &("::1".parse::<std::net::IpAddr>().unwrap(), port).into(),
        Duration::from_millis(300),
    );
    assert!(v6.is_err(), "the listener answered on [::1]:{port}");

    // A stray request first is answered 404 and waited past; the real redirect then finishes it.
    let state = one(&p.auth_url, "state");
    let stray = browse(port, "/favicon.ico".into());
    std::thread::sleep(Duration::from_millis(100));
    let b = browse(port, format!("/callback?state={state}&code=code-one"));
    let fake = Fake::new(|_| Ok(good_answer("at-one", Some("rt-one"))));
    let store = MemStore::default();
    finish(p, Duration::from_secs(10), &fake, &store).unwrap();
    assert!(stray.join().unwrap().starts_with("HTTP/1.1 404"));
    assert!(b.join().unwrap().starts_with("HTTP/1.1 200"));
    // One redirect only: the port is closed after it.
    let again =
        TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300));
    assert!(
        again.is_err(),
        "the listener still takes connections after its one redirect"
    );
    assert_eq!(fake.posts().len(), 1);

    // Timeout with no browser: refused in bounded time, nothing posted or kept.
    let p = start(&ep(), client(), ID, &["s"]).unwrap();
    let fake = Fake::new(|_| Ok(good_answer("at-t", Some("rt-t"))));
    let store = MemStore::default();
    let t0 = Instant::now();
    let e = finish(p, Duration::from_millis(300), &fake, &store).unwrap_err();
    assert!(
        t0.elapsed() < Duration::from_secs(3),
        "took {:?}",
        t0.elapsed()
    );
    assert!(e.to_string().contains("no answer"), "{e}");
    assert!(fake.posts().is_empty());
    assert_eq!(kept(&store, GOOGLE_TOKEN_VAR), None);

    // Cancel.
    let p = start(&ep(), client(), ID, &["s"]).unwrap();
    let c = p.canceller();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        c.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    let t0 = Instant::now();
    let e = finish(p, Duration::from_secs(30), &fake, &store).unwrap_err();
    assert!(t0.elapsed() < Duration::from_secs(3));
    assert!(e.to_string().contains("cancel"), "{e}");
}

/// Lens 1 and 2: whatever the token endpoint answers (a refusal, a failure, a 200 without a token, a 200 without a
/// refresh token) with the code, the secret and the verifier echoed in it, none reaches the error, its Debug, the Debug of
/// Client or Pending, or the browser's page; nothing is kept.
#[test]
fn rev_exchange_failures_never_echo_code_secret_or_verifier() {
    let echo = |form: &str| {
        format!(
            "code={} secret={} verifier={} redirect={}",
            one(form, "code"),
            one(form, "client_secret"),
            one(form, "code_verifier"),
            one(form, "redirect_uri")
        )
    };
    let answers: Vec<Answer> = vec![
        Box::new(move |f| Err(Failed::Status(echo(f)))),
        Box::new(move |f| Err(Failed::Other(echo(f)))),
        Box::new(move |f| {
            Ok(
                serde_json::json!({"error": "invalid_grant", "error_description": echo(f)})
                    .to_string(),
            )
        }),
        Box::new(move |f| Ok(serde_json::json!({"note": echo(f)}).to_string())),
        Box::new(move |f| Ok(good_answer(&echo(f).replace(' ', "_"), None))),
        Box::new(move |f| {
            Ok(
                serde_json::json!({"access_token": echo(f).replace(' ', "_"), "token_type": "mac"})
                    .to_string(),
            )
        }),
    ];
    for (i, answer) in answers.into_iter().enumerate() {
        let p = start(&ep(), client(), ID, &["s"]).unwrap();
        let state = one(&p.auth_url, "state");
        let pend_dbg = format!("{p:?}");
        let cli_dbg = format!("{:?}", client());
        assert!(
            !pend_dbg.contains(&state) && !pend_dbg.contains(SECRET),
            "{pend_dbg}"
        );
        assert!(!cli_dbg.contains(SECRET), "{cli_dbg}");
        let code = format!("code-echo-{i}-rev1232");
        let fake = Fake {
            posts: Mutex::new(vec![]),
            answer,
        };
        let store = MemStore::default();
        let b = browse(
            p.listener_port,
            format!("/callback?state={state}&code={code}"),
        );
        let e = finish(p, Duration::from_secs(10), &fake, &store).unwrap_err();
        let page = b.join().unwrap();
        let verifier = one(&fake.posts()[0].1, "code_verifier");
        for shown in [e.to_string(), format!("{e:?}"), page.clone()] {
            for s in [code.as_str(), SECRET, verifier.as_str(), state.as_str()] {
                assert!(!shown.contains(s), "answer {i}: {s:?} reached {shown:?}");
            }
        }
        assert_eq!(kept(&store, GOOGLE_TOKEN_VAR), None, "answer {i}");
        assert_eq!(kept(&store, OAUTH_REFRESH_KEY), None, "answer {i}");
    }
}

fn plant(store: &MemStore, rt: &str, expires_at: u64) {
    let item = serde_json::json!({"client_id": client().id, "client_secret": SECRET, "refresh_token": rt, "expires_at": expires_at});
    connector_store_in(store, ID, OAUTH_REFRESH_KEY, &item.to_string()).unwrap();
    connector_store_in(store, ID, GOOGLE_TOKEN_VAR, "at-old-rev1232").unwrap();
}

fn item(store: &MemStore) -> serde_json::Value {
    serde_json::from_str(&kept(store, OAUTH_REFRESH_KEY).unwrap()).unwrap()
}

/// Lens 1: on refresh a rotated refresh token is kept and used next time, the client secret stays, and an answer
/// without a new refresh token keeps the old one. The margin is honoured.
#[test]
fn rev_refresh_stores_a_rotated_refresh_token_and_keeps_the_secret() {
    let t = now();
    let store = MemStore::default();
    plant(&store, "rt-rev1232-A", t + 301);
    let fake = Fake::new(|form| {
        let next = match one(form, "refresh_token").as_str() {
            "rt-rev1232-A" => "rt-rev1232-B",
            "rt-rev1232-B" => "rt-rev1232-C",
            other => panic!("refreshed with {other}"),
        };
        Ok(good_answer(&format!("at-for-{next}"), Some(next)))
    });
    assert!(
        !fresh(&fake, &ep(), &store, ID, t).unwrap(),
        "301 s left: no refresh"
    );
    assert!(fake.posts().is_empty());
    // Near expiry: refreshed, the rotated token kept.
    assert!(fresh(&fake, &ep(), &store, ID, t + 2).unwrap());
    let posts = fake.posts();
    assert_eq!(posts.len(), 1);
    assert_eq!(one(&posts[0].1, "grant_type"), "refresh_token");
    assert_eq!(one(&posts[0].1, "client_secret"), SECRET);
    assert_eq!(
        item(&store)["refresh_token"],
        "rt-rev1232-B",
        "the rotated refresh token is kept"
    );
    assert_eq!(item(&store)["client_secret"], SECRET);
    assert_eq!(
        kept(&store, GOOGLE_TOKEN_VAR).as_deref(),
        Some("at-for-rt-rev1232-B")
    );
    // The next refresh sends the rotated one.
    let at = item(&store)["expires_at"].as_u64().unwrap();
    assert!(at >= t + 2 + 3000, "expires_at moved on: {at}");
    assert!(fresh(&fake, &ep(), &store, ID, at).unwrap());
    assert_eq!(one(&fake.posts()[1].1, "refresh_token"), "rt-rev1232-B");
    assert_eq!(item(&store)["refresh_token"], "rt-rev1232-C");

    // No rotation: the old refresh token stays.
    let store = MemStore::default();
    plant(&store, "rt-keep", 0);
    let fake = Fake::new(|_| Ok(good_answer("at-new-keep", None)));
    assert!(fresh(&fake, &ep(), &store, ID, t).unwrap());
    assert_eq!(item(&store)["refresh_token"], "rt-keep");
    assert_eq!(
        kept(&store, GOOGLE_TOKEN_VAR).as_deref(),
        Some("at-new-keep")
    );
}

/// Lens 2: a refresh refused, unreachable, or answered without a token never quotes the refresh token, the secret or
/// the access token; a refusal deletes both items, a failure to reach keeps both.
#[test]
fn rev_refresh_failures_never_echo_the_refresh_token_or_secret() {
    let echo = |form: &str| {
        format!(
            "rt={} secret={} at-old-rev1232",
            one(form, "refresh_token"),
            one(form, "client_secret")
        )
    };
    let cases: Vec<(Answer, bool)> = vec![
        (Box::new(move |f| Err(Failed::Status(echo(f)))), false),
        (Box::new(move |f| Err(Failed::Other(echo(f)))), true),
        (
            Box::new(move |f| {
                Ok(
                    serde_json::json!({"error": "invalid_grant", "error_description": echo(f)})
                        .to_string(),
                )
            }),
            false,
        ),
        (
            Box::new(move |f| Ok(serde_json::json!({"note": echo(f)}).to_string())),
            true,
        ),
    ];
    for (i, (answer, keeps)) in cases.into_iter().enumerate() {
        let store = MemStore::default();
        plant(&store, "rt-secret-rev1232", 0);
        let fake = Fake {
            posts: Mutex::new(vec![]),
            answer,
        };
        let e = fresh(&fake, &ep(), &store, ID, now()).unwrap_err();
        for shown in [e.to_string(), format!("{e:?}")] {
            for s in ["rt-secret-rev1232", SECRET, "at-old-rev1232"] {
                assert!(!shown.contains(s), "case {i}: {s:?} reached {shown:?}");
            }
        }
        assert_eq!(
            kept(&store, OAUTH_REFRESH_KEY).is_some(),
            keeps,
            "case {i}: {e}"
        );
        assert_eq!(
            kept(&store, GOOGLE_TOKEN_VAR).is_some(),
            keeps,
            "case {i}: {e}"
        );
    }
}

/// Probe: an endpoint that answers an absurd `expires_in` must not panic the sign-in (overflow of `now + expires_in`).
#[test]
fn rev_an_absurd_expires_in_does_not_panic() {
    let p = start(&ep(), client(), ID, &["s"]).unwrap();
    let state = one(&p.auth_url, "state");
    let fake = Fake::new(|_| {
        Ok(serde_json::json!({"access_token": "at-x", "token_type": "Bearer", "expires_in": u64::MAX, "refresh_token": "rt-x"}).to_string())
    });
    let store = MemStore::default();
    let b = browse(p.listener_port, format!("/callback?state={state}&code=c"));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        finish(p, Duration::from_secs(10), &fake, &store)
    }));
    let _ = b.join();
    assert!(r.is_ok(), "finish panicked on expires_in = u64::MAX");
}
