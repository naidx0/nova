//! The server end to end over real loopback HTTP: code sign-in, machine attestation, the trusted-device
//! admit/revoke rules, sign-out-everywhere, and the bad-call paths (401/404/garbage JSON). The mailer is an
//! in-memory fake; no sendmail, no network beyond 127.0.0.1.
use seq_id::{
    attestation_message_v2, AttestPurpose, Attestation, Claims, Mailer, Registry, SqliteStore,
};
use seq_idd::claims::{GoogleClaims, Keys};
use seq_idd::{serve, App};
use seq_peer::id::Identity;
use sequence_core::sync::Mutex;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

#[derive(Clone, Default)]
struct SentMail(Arc<Mutex<Vec<(String, String)>>>);
impl Mailer for SentMail {
    fn send_code(&self, email: &str, code: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .push((email.to_string(), code.to_string()));
        Ok(())
    }
}

fn boot() -> (u16, SentMail) {
    boot_with(None)
}

fn boot_with(claims: Option<Box<dyn Claims + Send>>) -> (u16, SentMail) {
    boot_providers(claims, None)
}
fn boot_providers(
    claims: Option<Box<dyn Claims + Send>>,
    github: Option<seq_idd::github::GitHubClaims>,
) -> (u16, SentMail) {
    let mail = SentMail::default();
    let app = App {
        reg: Registry::new(SqliteStore::memory().unwrap()),
        mailer: Box::new(mail.clone()),
        claims,
        github,
    };
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let l = tokio::net::TcpListener::from_std(l).unwrap();
            serve(l, app).await.unwrap();
        });
    });
    (port, mail)
}

fn req(
    port: u16,
    method: &str,
    path: &str,
    auth: Option<&str>,
    body: &str,
) -> (u16, serde_json::Value) {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let auth = auth
        .map(|t| format!("authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    write!(
        c,
        "{method} {path} HTTP/1.1\r\nhost: 127.0.0.1\r\n{auth}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut res = String::new();
    c.read_to_string(&mut res).unwrap();
    let (head, body) = res.split_once("\r\n\r\n").unwrap();
    let code: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap();
    (code, serde_json::from_str(body).unwrap_or_default())
}

fn admission(port: u16, t: &str, p: &str, actor: &Identity, target: &Identity) -> String {
    let key = target.key().to_hex();
    let mut a = att_v2(port, Some(t), None, p, actor, AttestPurpose::Admit);
    a.name = seq_id::admission_digest(&key, None);
    a.sig = seq_peer::id::hex(&actor.sign(&attestation_message_v2(
        p,
        &actor.key(),
        &a.name,
        a.at,
        a.nonce.as_ref().unwrap(),
        AttestPurpose::Admit,
    )));
    serde_json::json!({"key":key,"attestation":a}).to_string()
}

fn removal(port: u16, t: &str, p: &str, actor: &Identity, target: &Identity) -> String {
    let key = target.key().to_hex();
    let mut a = att_v2(port, Some(t), None, p, actor, AttestPurpose::Revoke);
    a.name = seq_id::revocation_digest(&key);
    a.sig = seq_peer::id::hex(&actor.sign(&attestation_message_v2(
        p,
        &actor.key(),
        &a.name,
        a.at,
        a.nonce.as_ref().unwrap(),
        AttestPurpose::Revoke,
    )));
    serde_json::json!({"key":key,"attestation":a}).to_string()
}

fn sign_in(port: u16, mail: &SentMail, att: Option<Attestation>) -> (String, String) {
    mail.0.lock().unwrap().clear();
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/signin/code",
            None,
            r#"{"email":"ana@example.com"}"#
        )
        .0,
        204
    );
    let code = mail.0.lock().unwrap()[0].1.clone();
    let att = att.map(|a| format!(r#","attestation":{}"#, serde_json::json!(a)));
    let (code_r, v) = req(
        port,
        "POST",
        "/v1/signin",
        None,
        &format!(
            r#"{{"email":"ana@example.com","code":"{code}"{}}}"#,
            att.unwrap_or_default()
        ),
    );
    assert_eq!(code_r, 200, "{v}");
    (
        v["person"]["id"].as_str().unwrap().to_string(),
        v["session"].as_str().unwrap().to_string(),
    )
}

#[test]
fn the_whole_lifecycle_over_http() {
    let (port, mail) = boot();
    let (person, t) = sign_in(port, &mail, None);

    // Session, unauthenticated and authenticated.
    assert_eq!(req(port, "GET", "/v1/session", None, "").0, 401);
    let (c, v) = req(port, "GET", "/v1/session", Some(&t), "");
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["person"]["id"], person);
    assert!(v["machine"].is_null());

    // First computer registers pending, then self-admits (nothing active yet).
    let m1 = Identity::generate().unwrap();
    let (c, v) = req(
        port,
        "POST",
        "/v1/machines",
        Some(&t),
        &serde_json::json!({"attestation": att_v2(port,Some(&t),None,&person,&m1,AttestPurpose::Register)}).to_string(),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "pending");
    let (c, v) = req(
        port,
        "POST",
        "/v1/machines/admit",
        Some(&t),
        &admission(port, &t, &person, &m1, &m1),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "active");

    // Second computer: the unbound session admits nothing; a bound one does.
    let m2 = Identity::generate().unwrap();
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines",
            Some(&t),
            &serde_json::json!({"attestation": att_v2(port,Some(&t),None,&person,&m2,AttestPurpose::Register)}).to_string(),
        )
        .0,
        200
    );
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/admit",
            Some(&t),
            &admission(port, &t, &person, &m1, &m2),
        )
        .0,
        400
    );
    // Binding to an already-active machine needs a fresh attestation; a pending machine's attestation binds
    // nothing. (A fresh unbound session, so `t` stays unbound for the revoke checks below.)
    let (_, t2) = sign_in(port, &mail, None);
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/session/bind",
            Some(&t2),
            &serde_json::json!({"attestation": att_v2(port,Some(&t),None,&person,&m2,AttestPurpose::Bind)}).to_string(),
        )
        .0,
        400
    );
    let (c, v) = req(
        port,
        "POST",
        "/v1/session/bind",
        Some(&t2),
        &serde_json::json!({"attestation": att_v2(port,Some(&t),None,&person,&m1,AttestPurpose::Bind)}).to_string(),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["machine"], m1.key().to_hex());

    let (_, bound) = sign_in(
        port,
        &mail,
        Some(att_v2(
            port,
            None,
            Some("ana@example.com"),
            &person,
            &m1,
            AttestPurpose::Signin,
        )),
    );
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/admit",
            Some(&bound),
            &admission(port, &bound, &person, &m1, &m2),
        )
        .0,
        200
    );
    let (c, v) = req(port, "GET", "/v1/machines", Some(&bound), "");
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["machines"].as_array().unwrap().len(), 2);

    // Revoke: not itself, not from an unbound session; the bound one works.
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/revoke",
            Some(&bound),
            &removal(port, &bound, &person, &m1, &m1),
        )
        .0,
        400
    );
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/revoke",
            Some(&t),
            &removal(port, &t, &person, &m1, &m2),
        )
        .0,
        400
    );
    // A bound session without its computer's fresh signature removes nothing.
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/revoke",
            Some(&bound),
            &format!(r#"{{"key":"{}"}}"#, m2.key().to_hex()),
        )
        .0,
        400
    );
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/revoke",
            Some(&bound),
            &removal(port, &bound, &person, &m1, &m2),
        )
        .0,
        204
    );

    // Sign out everywhere: every session dies.
    assert_eq!(req(port, "POST", "/v1/signout", Some(&bound), "").0, 204);
    assert_eq!(req(port, "GET", "/v1/session", Some(&bound), "").0, 401);
}

fn att_v2(
    port: u16,
    auth: Option<&str>,
    email: Option<&str>,
    person_id: &str,
    who: &Identity,
    purpose: AttestPurpose,
) -> Attestation {
    let mut body = format!(r#"{{"purpose":"{}"}}"#, purpose.as_str());
    if let Some(email) = email {
        body = format!(r#"{{"email":"{email}","purpose":"{}"}}"#, purpose.as_str());
    }
    let (c, v) = req(port, "POST", "/v1/nonce", auth, &body);
    assert_eq!(c, 200, "{v}");
    let nonce = v["nonce"].as_str().unwrap();
    let key = who.key();
    let at = seq_id::now();
    Attestation {
        key: key.to_hex(),
        name: "MacBook Pro".into(),
        at,
        sig: seq_peer::id::hex(&who.sign(&attestation_message_v2(
            person_id,
            &key,
            "MacBook Pro",
            at,
            nonce,
            purpose,
        ))),
        nonce: Some(nonce.into()),
        purpose: Some(purpose),
    }
}

#[test]
fn v2_nonces_are_issued_single_use_and_purpose_bound_over_http() {
    let (port, mail) = boot();
    let (person, t) = sign_in(port, &mail, None);
    let who = Identity::generate().unwrap();
    let a = att_v2(port, Some(&t), None, &person, &who, AttestPurpose::Register);
    let (c, v) = req(
        port,
        "POST",
        "/v1/machines",
        Some(&t),
        &serde_json::json!({"attestation": a}).to_string(),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines",
            Some(&t),
            &serde_json::json!({"attestation": a}).to_string(),
        )
        .0,
        400,
        "the same signed proof cannot be replayed"
    );

    let wrong = att_v2(port, Some(&t), None, &person, &who, AttestPurpose::Register);
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/session/bind",
            Some(&t),
            &serde_json::json!({"attestation": wrong}).to_string(),
        )
        .0,
        400,
        "a register nonce cannot feed bind"
    );

    let (c, v) = req(
        port,
        "POST",
        "/v1/nonce",
        None,
        r#"{"email":"ghost@example.com","purpose":"signin"}"#,
    );
    assert_eq!(c, 200, "{v}");
    assert!(v["nonce"].is_string());
}

#[test]
fn google_sign_in_over_http() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};

    // The same test-only key claims.rs's unit tests use (PKCS#1 DER, base64; it signs nothing real).
    const PRIV: &str = "MIIEpAIBAAKCAQEAsqlGtsp6ztQ1PrrWK6ry1e9S+PPyfNZR8PIN5txIRagCkiJMbymwNjzLXw2ksJRcSpyYSHb18evE/Xt4V/ZIIJs8e++Ke3Rn6lFCeeSKKShXlzV1pL6MZRC3L1a8/OfkdA+UQRSCP2C5UmWg+xhLoSKhr+yCTbrwzCPs1aKWv6MXaB1M3JPqJlqZcE/wxYs+37QA2mqlX1TQ1jp+LyT00yk27w1N29AC45TZHz/wM1GvhNM2ETxWRIY5zITC8zKgcErv2kj09hbSRr+hmxCBoT8HXQgbNWl/POEdMFyC1xGOqkXp5/2/M+vFh35pwgDLqpkbAofwQAsTP7HYg3OlvwIDAQABAoIBACHt384K+fOZfVsiZFX6qw9R2fIJcf2fPgSCE33KS7dexs410UozIpHKTd0JXENkiXpp7smkPeTpn4l8D0i1LtFyabQns6bqXmmzcOpxKoPSc3/12RemUEdJO2C0GkP1Tf90jfUmDe43UjqBrmbBIGvDhe1A/yX/4IcEM5AGxpYx85K3Af4XsxqwOEGmtsgKu5+JS8fwkQnZnNygh1N+frjOtjYHdQ7w2brvU6MT4MlWGRhJQ9eBjFI8T9rZUcHttP1IFAnKYxXBswLM+j96BPnIDgiVSMCoFHB9fOtewvxHehEnSR8itxEQ3aHaSIZRv3C8ffiWu+gO3mIpZABdt4ECgYEA3WeglEQLSooDSwBB7+L0B1GI8/TmpWEJGGC+tWWsWdbLgX8OAWDIvEvhMq3bTSkQy54mOW4JyG4XWf5dvHkQ4VcS6CdtU6GYIh+ufwNciPJZ9yHoEfDaE6zONqkkqyh5cf7iPrxZcjrfeWQ5/vOIGpJrXHUkgxsj1YLP1PoPyeECgYEAzpPfJioAwxrFaaHkxkoaaX2xtUn3fptOF4XzfvxHpaeiTjUtWcKHE6sjXlH5T7YRSPfyOBDNB5wWOHls/PLXRLGHpUJBWINquHO/dIeST7wUK3386xLuV+2p41fK/BvOKOpibcjKjfmVj0J+FaOZsG0hJEN9lGoUuvsg/gd7o58CgYEA0qbP34FGBOt+6pMaKTUT3Qq0dPgjomHKl4kkqc5Mx0VYZqMOHj2Jf63qW5+Ssb1Kn5Ce6bFKWYp1aUhcwv+lEeEYug0ZNaLf7keabHo0Ro/fDQUTmk5ADswxf0w6+SYPNmi9tdbae5aMHSFBFNN8QVviDhveW2ctFu3Y89ffwcECgYARFMMP2ctEVrNaH6vWBYyXinAmSF5xlo/nfAj9SAj4lpriEp2UXXRj2PPMucR+pdRaDz51ClaZuXtQ4iFz7PSF1pQbwxW6JuutIs0C6q7bbvbP/dPq8B7LIHi6tqivHfF3CqJm54JwKOIH/XyFd4iewPdLk1UP75GVQGyi9KVxiwKBgQDNfhUEE3/+y1S5pN2HYSJDNj56cn2Jme1900akcMXCUPdTlYMxszi7MTfuSAw9Ctz9V8YNrx6IcdXFjPyjVMJMRi716u8tQG05ZPiQXfYp1w9/jLkrEFR3euwxvLSPB92r/1QJI5onCWxgHvxPnx6haXpBJXTqHEApYDVgqzPQhw==";
    const N: &str = "sqlGtsp6ztQ1PrrWK6ry1e9S-PPyfNZR8PIN5txIRagCkiJMbymwNjzLXw2ksJRcSpyYSHb18evE_Xt4V_ZIIJs8e--Ke3Rn6lFCeeSKKShXlzV1pL6MZRC3L1a8_OfkdA-UQRSCP2C5UmWg-xhLoSKhr-yCTbrwzCPs1aKWv6MXaB1M3JPqJlqZcE_wxYs-37QA2mqlX1TQ1jp-LyT00yk27w1N29AC45TZHz_wM1GvhNM2ETxWRIY5zITC8zKgcErv2kj09hbSRr-hmxCBoT8HXQgbNWl_POEdMFyC1xGOqkXp5_2_M-vFh35pwgDLqpkbAofwQAsTP7HYg3Olvw";
    struct Fixed(String);
    impl Keys for Fixed {
        fn jwks(&self) -> Result<String, String> {
            Ok(self.0.clone())
        }
    }
    let (port, _mail) = boot_with(Some(Box::new(GoogleClaims::new(
        "client-x",
        Box::new(Fixed(
            serde_json::json!({"keys": [{"kty": "RSA", "kid": "k1", "n": N, "e": "AQAB"}]})
                .to_string(),
        )),
    ))));

    assert_eq!(
        req(port, "GET", "/v1/signin/google/client", None, "").1["client_id"],
        "client-x"
    );
    let jwt = |body: serde_json::Value| {
        let key = RsaKeyPair::from_der(
            &base64::engine::general_purpose::STANDARD
                .decode(PRIV)
                .unwrap(),
        )
        .unwrap();
        let h = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","kid":"k1","typ":"JWT"}"#);
        let b = URL_SAFE_NO_PAD.encode(body.to_string());
        let mut sig = vec![0u8; key.public().modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &ring::rand::SystemRandom::new(),
            format!("{h}.{b}").as_bytes(),
            &mut sig,
        )
        .unwrap();
        format!("{h}.{b}.{}", URL_SAFE_NO_PAD.encode(sig))
    };
    let valid = || {
        serde_json::json!({
            "iss": "https://accounts.google.com", "aud": "client-x",
            "exp": seq_id::now() / 1000 + 3600,
            "email": "ana@example.com", "email_verified": true
        })
    };

    // A token Google really signed opens the same person as the email code would.
    let (c, v) = req(
        port,
        "POST",
        "/v1/signin/google",
        None,
        &serde_json::json!({"credential": jwt(valid())}).to_string(),
    );
    assert_eq!(c, 200, "{v}");
    let person = v["person"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["person"]["email"], "ana@example.com");
    assert!(v["session"].is_string());
    let (c2, v2) = req(
        port,
        "POST",
        "/v1/signin/google",
        None,
        &serde_json::json!({"credential": jwt(valid())}).to_string(),
    );
    assert_eq!(c2, 200, "{v2}");
    assert_eq!(v2["person"]["id"], person);

    // A token for another service is refused, so is garbage.
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/signin/google",
            None,
            &serde_json::json!({"credential": jwt(serde_json::json!({
                "iss": "https://accounts.google.com", "aud": "someone-else",
                "exp": seq_id::now() / 1000 + 3600,
                "email": "ana@example.com", "email_verified": true
            }))})
            .to_string()
        )
        .0,
        400
    );
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/signin/google",
            None,
            r#"{"credential":"nope"}"#
        )
        .0,
        400
    );

    // And a registry with no client id set refuses the route cleanly.
    let (port2, _mail2) = boot();
    let (c3, v3) = req(
        port2,
        "POST",
        "/v1/signin/google",
        None,
        r#"{"credential":"nope"}"#,
    );
    assert_eq!(c3, 400, "{v3}");
    assert!(v3["error"].as_str().unwrap().contains("not set up"));
}

#[test]
fn bad_calls_get_their_own_status() {
    let (port, _mail) = boot();
    assert_eq!(req(port, "GET", "/v1/nothing", None, "").0, 404);
    assert_eq!(req(port, "POST", "/v1/signin/code", None, "{").0, 400);
    assert_eq!(req(port, "GET", "/v1/machines", None, "").0, 401);
    // A session field that is not a Bearer token does not authenticate.
    assert_eq!(req(port, "GET", "/v1/session", Some(""), "").0, 401);
}

#[test]
fn a_silent_connection_does_not_stall_the_server() {
    let (port, _mail) = boot();
    let _idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(req(port, "GET", "/v1/session", None, "").0);
    });
    let code = rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("the server answered nobody while one connection sat silent");
    assert_eq!(code, 401);
}

/// The app offers only the sign-ins `/health` names: email always (seq-idd mails codes), GitHub and Google once their
/// client ids set them up.
#[test]
fn health_names_the_sign_ins_set_up() {
    struct Nobody;
    impl Claims for Nobody {
        fn email_of(&self, _: &str) -> Result<String, String> {
            Err("no".into())
        }
    }
    impl seq_idd::github::GitHubHttp for Nobody {
        fn request(
            &self,
            _: &str,
            _: Option<serde_json::Value>,
            _: Option<&str>,
        ) -> Result<(u16, serde_json::Value), String> {
            Err("no".into())
        }
    }
    let health = |port| {
        let (code, v) = req(port, "GET", "/health", None, "");
        assert_eq!(
            (code, &v["ok"], &v["service"]),
            (200, &true.into(), &"seq-idd".into()),
            "{v}"
        );
        v["auth"].clone()
    };
    // A verifier with a client id: the app's Google button asks `/v1/signin/google/client` for it.
    struct Google;
    impl Claims for Google {
        fn client_id(&self) -> Option<&str> {
            Some("test")
        }
        fn email_of(&self, _: &str) -> Result<String, String> {
            Err("no".into())
        }
    }
    assert_eq!(health(boot().0), serde_json::json!(["email"]));
    let github = || seq_idd::github::GitHubClaims::new("test", Box::new(Nobody));
    let (port, _) = boot_providers(Some(Box::new(Google)), Some(github()));
    assert_eq!(
        health(port),
        serde_json::json!(["github", "google", "email"])
    );
    // A verifier with no client id cannot start a Google sign-in, so Google is not offered.
    let (port, _) = boot_providers(Some(Box::new(Nobody)), Some(github()));
    assert_eq!(health(port), serde_json::json!(["github", "email"]));
}

#[test]
fn github_disabled_fails_closed() {
    let (port, _) = boot();
    for path in ["/v1/signin/github/device", "/v1/signin/github/poll"] {
        let (c, v) = req(port, "POST", path, None, "{}");
        assert_eq!(c, 400);
        assert!(v["error"].as_str().unwrap().contains("not set up"));
    }
}

#[test]
fn github_device_flow_disabled_gives_the_server_owner_a_fix() {
    use seq_idd::github::{GitHubClaims, GitHubHttp};
    use serde_json::{json, Value};

    struct Reply(u16, &'static str);
    impl GitHubHttp for Reply {
        fn request(
            &self,
            _: &str,
            _: Option<Value>,
            _: Option<&str>,
        ) -> Result<(u16, Value), String> {
            Ok((
                self.0,
                json!({"error":self.1,"error_description":"private details"}),
            ))
        }
    }

    let mut replies = vec![];
    for status in [200, 400] {
        let github = GitHubClaims::new("test", Box::new(Reply(status, "device_flow_disabled")));
        let other = GitHubClaims::new("test", Box::new(Reply(status, "other")));
        let (control, _) = boot_providers(None, Some(other));
        let (port, _) = boot_providers(None, Some(github));
        for (path, body, generic) in [
            (
                "/v1/signin/github/device",
                "{}",
                "Invalid GitHub device authorization",
            ),
            (
                "/v1/signin/github/poll",
                r#"{"device_code":"d"}"#,
                "GitHub authorization refused",
            ),
        ] {
            let error = if status == 200 {
                generic
            } else {
                "GitHub sign-in failed"
            };
            assert_eq!(
                req(control, "POST", path, None, body),
                (400, json!({"error":error}))
            );
            replies.push(req(port, "POST", path, None, body));
        }
    }
    let message = "Ask the server owner to enable Device Flow for the GitHub app.";
    assert_eq!(replies, vec![(400, json!({"error":message})); 4]);
}

#[test]
fn github_device_flow_shares_only_a_verified_email_and_no_code_route_exists() {
    use seq_idd::github::{GitHubClaims, GitHubHttp};
    use serde_json::{json, Value};
    struct Fake;
    impl GitHubHttp for Fake {
        fn request(
            &self,
            path: &str,
            body: Option<Value>,
            bearer: Option<&str>,
        ) -> Result<(u16, Value), String> {
            let body = body.unwrap_or_default();
            let response = match path {
                "/login/device/code" => {
                    json!({"verification_uri":"https://github.com/login/device","user_code":"ABCD-EFGH","expires_in":900,"interval":5,"device_code":"issued"})
                }
                "/login/oauth/access_token" => match body["device_code"]
                    .as_str()
                    .or(body["code"].as_str())
                    .unwrap()
                {
                    "issued" | "authorized" => json!({"access_token":"verified"}),
                    "unverified" => json!({"access_token":"unverified"}),
                    "disabled" => return Ok((403, json!({"error":"device_flow_disabled"}))),
                    "waiting" => json!({"error":"authorization_pending"}),
                    "slow" => json!({"error":"slow_down","interval":10}),
                    _ => json!({"error":"expired_token"}),
                },
                "/user/emails" => {
                    json!([{"email":"other@example.com","primary":false,"verified":true},{"email":"ana@example.com","primary":true,"verified":bearer==Some("verified")}])
                }
                _ => panic!("unexpected route"),
            };
            Ok((200, response))
        }
    }
    let (port, _) = boot_providers(None, Some(GitHubClaims::new("test", Box::new(Fake))));
    let post = |path: &str, data: Value| req(port, "POST", path, None, &data.to_string());
    let (code, device) = post("/v1/signin/github/device", json!({}));
    assert_eq!(code, 200);
    assert_eq!(device["interval"], 5);
    let poll = |code: &str| post("/v1/signin/github/poll", json!({"device_code":code}));
    assert_eq!(
        poll("disabled"),
        (
            400,
            json!({"error":"Ask the server owner to enable Device Flow for the GitHub app."})
        )
    );
    assert_eq!(poll("expired").0, 400);
    assert_eq!(poll("waiting").1["pending"], true);
    assert_eq!(poll("slow").1["interval"], 10);
    let (code, ok) = poll(device["device_code"].as_str().unwrap());
    assert_eq!(code, 200);
    assert_eq!(ok["person"]["email"], "ana@example.com");
    assert!(ok["session"].is_string());
    assert!(ok.get("access_token").is_none());
    assert_eq!(poll("unverified").0, 400);
    // An OAuth code, bound to no state, redirect or verifier, redeems nothing here.
    assert_eq!(
        post("/v1/signin/github", json!({"code":"authorized"})).0,
        404
    );
}

/// A provider that counts its calls and takes `delay` to answer each.
struct SlowGitHub {
    calls: Arc<std::sync::atomic::AtomicUsize>,
    delay: std::time::Duration,
}
impl seq_idd::github::GitHubHttp for SlowGitHub {
    fn request(
        &self,
        path: &str,
        _body: Option<serde_json::Value>,
        _bearer: Option<&str>,
    ) -> Result<(u16, serde_json::Value), String> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(self.delay); // wait: a provider that is slow to answer, which nobody else may wait on
        assert_eq!(path, "/login/device/code");
        Ok((
            200,
            serde_json::json!({"verification_uri":"https://github.com/login/device","user_code":"ABCD-EFGH","expires_in":900,"interval":5,"device_code":"issued"}),
        ))
    }
}

fn slow_github(delay_ms: u64) -> (u16, Arc<std::sync::atomic::AtomicUsize>) {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let http = SlowGitHub {
        calls: calls.clone(),
        delay: std::time::Duration::from_millis(delay_ms),
    };
    let (port, _) = boot_providers(
        None,
        Some(seq_idd::github::GitHubClaims::new("test", Box::new(http))),
    );
    (port, calls)
}

#[test]
fn a_slow_sign_in_provider_does_not_stall_every_other_call() {
    let (port, calls) = slow_github(3000);
    let slow =
        std::thread::spawn(move || req(port, "POST", "/v1/signin/github/device", None, "{}").0);
    while calls.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        std::thread::yield_now();
    }
    let start = std::time::Instant::now();
    assert_eq!(req(port, "GET", "/v1/session", None, "").0, 401);
    assert!(
        start.elapsed() < std::time::Duration::from_millis(1500),
        "a session check waited {:?} behind a GitHub call",
        start.elapsed()
    );
    assert_eq!(slow.join().unwrap(), 200);
}

/// `req` with one more header: a proxy in front names the client it serves.
fn req_from(port: u16, path: &str, forwarded: &str) -> u16 {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        c,
        "POST {path} HTTP/1.1\r\nhost: 127.0.0.1\r\nx-forwarded-for: {forwarded}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
    )
    .unwrap();
    let mut res = String::new();
    c.read_to_string(&mut res).unwrap();
    res.split_whitespace().nth(1).unwrap().parse().unwrap()
}

#[test]
fn one_client_cannot_flood_the_github_routes() {
    let (port, calls) = slow_github(0);
    let codes: Vec<u16> = (0..30)
        .map(|_| req(port, "POST", "/v1/signin/github/device", None, "{}").0)
        .collect();
    assert!(codes[..20].iter().all(|c| *c == 200), "{codes:?}");
    assert!(codes[20..].iter().all(|c| *c == 429), "{codes:?}");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 20);
    // The limit is per client: behind a proxy on this host, another client still signs in.
    assert_eq!(
        req_from(port, "/v1/signin/github/device", "203.0.113.7"),
        200
    );
    assert_eq!(
        req_from(port, "/v1/signin/github/device", "203.0.113.9, 127.0.0.1"),
        429
    );
    // The rest of the registry answers the flooding client as before.
    assert_eq!(req(port, "GET", "/v1/session", None, "").0, 401);
}
