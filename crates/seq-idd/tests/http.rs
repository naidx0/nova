//! The server end to end over real loopback HTTP: code sign-in, machine attestation, the trusted-device
//! admit/revoke rules, sign-out-everywhere, and the bad-call paths (401/404/garbage JSON). The mailer is an
//! in-memory fake; no sendmail, no network beyond 127.0.0.1.
use seq_id::{
    attestation_message, attestation_message_v2, AttestPurpose, Attestation, Claims, Mailer,
    Registry, SqliteStore,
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
    let mail = SentMail::default();
    let app = App {
        reg: Registry::new(SqliteStore::memory().unwrap()),
        mailer: Box::new(mail.clone()),
        claims,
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

fn att(person_id: &str, who: &Identity, name: &str) -> Attestation {
    let key = who.key();
    let at = seq_id::now();
    Attestation {
        key: key.to_hex(),
        name: name.into(),
        at,
        sig: seq_peer::id::hex(&who.sign(&attestation_message(person_id, &key, name, at))),
        nonce: None,
        purpose: None,
    }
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
        &serde_json::json!({"attestation": att(&person, &m1, "MacBook Pro")}).to_string(),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["state"], "pending");
    let (c, v) = req(
        port,
        "POST",
        "/v1/machines/admit",
        Some(&t),
        &format!(r#"{{"key":"{}"}}"#, m1.key().to_hex()),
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
            &serde_json::json!({"attestation": att(&person, &m2, "studio-pc")}).to_string(),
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
            &format!(r#"{{"key":"{}"}}"#, m2.key().to_hex()),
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
            &serde_json::json!({"attestation": att(&person, &m2, "studio-pc")}).to_string(),
        )
        .0,
        400
    );
    let (c, v) = req(
        port,
        "POST",
        "/v1/session/bind",
        Some(&t2),
        &serde_json::json!({"attestation": att(&person, &m1, "MacBook Pro")}).to_string(),
    );
    assert_eq!(c, 200, "{v}");
    assert_eq!(v["machine"], m1.key().to_hex());

    let (_, bound) = sign_in(port, &mail, Some(att(&person, &m1, "MacBook Pro")));
    assert_eq!(
        req(
            port,
            "POST",
            "/v1/machines/admit",
            Some(&bound),
            &format!(r#"{{"key":"{}"}}"#, m2.key().to_hex()),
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
            &format!(r#"{{"key":"{}"}}"#, m1.key().to_hex()),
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
            &format!(r#"{{"key":"{}"}}"#, m2.key().to_hex()),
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
