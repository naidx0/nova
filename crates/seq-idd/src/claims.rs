//! "Sign in with Google" for `POST /v1/signin/google`: check a Google ID token against the public
//! keys at `https://www.googleapis.com/oauth2/v3/certs` (Google rotates them on the order of
//! weeks). One HTTPS GET over the system `curl` — TLS stays out of the binary, the same choice
//! `seq-shell`'s account client made. The token proves an email; the registry does the rest.
//!
//! A `kid` the cache does not know triggers one refetch, at most once a minute: a spray of bad
//! key ids cannot turn this into a proxy that hammers Google.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use seq_id::{now, Claims};
use serde::Deserialize;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::process::Command;

const JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
const REFETCH_MS: i64 = 60 * 1000;

/// Where the key set comes from; the server uses [`CurlKeys`], tests a fixed or scripted set.
pub trait Keys {
    fn jwks(&self) -> Result<String, String>;
}

/// `curl -fsS` for the one HTTPS GET; the proxy in front of seq-idd already terminates TLS, so
/// this process never holds a certificate private key either.
pub struct CurlKeys;

impl Keys for CurlKeys {
    fn jwks(&self) -> Result<String, String> {
        let mut c = Command::new("curl");
        c.args(["-fsS", "--max-time", "10", JWKS_URL])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        sequence_core::process::hide_console(&mut c);
        let out = c
            .output()
            .map_err(|e| format!("could not start curl: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "Google's keys did not download: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        String::from_utf8(out.stdout).map_err(|_| "Google's keys were not UTF-8".into())
    }
}

/// Checks Google ID tokens for one OAuth client id.
pub struct GoogleClaims {
    client_id: String,
    keys: Box<dyn Keys + Send>,
    cache: RefCell<Cache>,
}

#[derive(Default)]
struct Cache {
    /// `kid` -> (modulus, exponent), big-endian like the JWK fields.
    keys: BTreeMap<String, (Vec<u8>, Vec<u8>)>,
    fetched_at: i64,
}

#[derive(Deserialize)]
struct Jwks {
    keys: Vec<Jwk>,
}
#[derive(Deserialize)]
struct Jwk {
    kty: String,
    kid: Option<String>,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
}
#[derive(Deserialize)]
struct Body {
    iss: String,
    aud: String,
    exp: i64,
    email: String,
    email_verified: Option<bool>,
}

impl GoogleClaims {
    /// The production verifier: Google's public key set over `curl`.
    pub fn live(client_id: &str) -> Self {
        Self::new(client_id, Box::new(CurlKeys))
    }

    pub fn new(client_id: &str, keys: Box<dyn Keys + Send>) -> Self {
        GoogleClaims {
            client_id: client_id.into(),
            keys,
            cache: RefCell::new(Cache::default()),
        }
    }

    fn key_for(&self, kid: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
        let mut cache = self.cache.borrow_mut();
        if !cache.keys.contains_key(kid) && now() - cache.fetched_at > REFETCH_MS {
            cache.fetched_at = now();
            let jwks: Jwks = crate::json_from_str(&self.keys.jwks()?)
                .map_err(|_| "Google's keys were not the expected JSON".to_string())?;
            cache.keys = jwks
                .keys
                .iter()
                .filter(|k| k.kty == "RSA")
                .filter_map(|k| {
                    Some((
                        k.kid.clone()?,
                        (
                            URL_SAFE_NO_PAD.decode(&k.n).ok()?,
                            URL_SAFE_NO_PAD.decode(&k.e).ok()?,
                        ),
                    ))
                })
                .collect();
        }
        cache
            .keys
            .get(kid)
            .cloned()
            .ok_or_else(|| "Google did not sign this token".to_string())
    }
}

fn decode<T: serde::de::DeserializeOwned>(part: &str) -> Result<T, String> {
    crate::json_from_slice(
        &URL_SAFE_NO_PAD
            .decode(part)
            .map_err(|_| "the sign-in is not a Google token".to_string())?,
    )
    .map_err(|_| "the sign-in is not a Google token".to_string())
}

impl Claims for GoogleClaims {
    fn client_id(&self) -> Option<&str> {
        Some(&self.client_id)
    }
    fn email_of(&self, credential: &str) -> Result<String, String> {
        let parts: Vec<&str> = credential.split('.').collect();
        if parts.len() != 3 {
            return Err("the sign-in is not a Google token".into());
        }
        let h: Header = decode(parts[0])?;
        if h.alg != "RS256" {
            return Err("the sign-in is not signed the way Google signs".into());
        }
        let (n, e) = self.key_for(&h.kid)?;
        let sig = URL_SAFE_NO_PAD
            .decode(parts[2])
            .map_err(|_| "the sign-in signature is not a signature".to_string())?;
        RsaPublicKeyComponents { n: &n, e: &e }
            .verify(
                &RSA_PKCS1_2048_8192_SHA256,
                format!("{}.{}", parts[0], parts[1]).as_bytes(),
                &sig,
            )
            .map_err(|_| "the sign-in signature does not check".to_string())?;
        let b: Body = decode(parts[1])?;
        if !matches!(
            b.iss.as_str(),
            "accounts.google.com" | "https://accounts.google.com"
        ) {
            return Err("the sign-in did not come from Google".into());
        }
        if b.aud != self.client_id {
            return Err("the sign-in was not meant for this service".into());
        }
        if b.exp * 1000 <= now() {
            return Err("the sign-in has expired; sign in with Google again".into());
        }
        if b.email.is_empty() || b.email_verified != Some(true) {
            return Err("the sign-in did not prove an email".into());
        }
        Ok(b.email)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;
    use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};

    // A test-only RSA key (PKCS#1 DER, base64), generated for these tests — it signs nothing real.
    const PRIV: &str = "MIIEpAIBAAKCAQEAsqlGtsp6ztQ1PrrWK6ry1e9S+PPyfNZR8PIN5txIRagCkiJMbymwNjzLXw2ksJRcSpyYSHb18evE/Xt4V/ZIIJs8e++Ke3Rn6lFCeeSKKShXlzV1pL6MZRC3L1a8/OfkdA+UQRSCP2C5UmWg+xhLoSKhr+yCTbrwzCPs1aKWv6MXaB1M3JPqJlqZcE/wxYs+37QA2mqlX1TQ1jp+LyT00yk27w1N29AC45TZHz/wM1GvhNM2ETxWRIY5zITC8zKgcErv2kj09hbSRr+hmxCBoT8HXQgbNWl/POEdMFyC1xGOqkXp5/2/M+vFh35pwgDLqpkbAofwQAsTP7HYg3OlvwIDAQABAoIBACHt384K+fOZfVsiZFX6qw9R2fIJcf2fPgSCE33KS7dexs410UozIpHKTd0JXENkiXpp7smkPeTpn4l8D0i1LtFyabQns6bqXmmzcOpxKoPSc3/12RemUEdJO2C0GkP1Tf90jfUmDe43UjqBrmbBIGvDhe1A/yX/4IcEM5AGxpYx85K3Af4XsxqwOEGmtsgKu5+JS8fwkQnZnNygh1N+frjOtjYHdQ7w2brvU6MT4MlWGRhJQ9eBjFI8T9rZUcHttP1IFAnKYxXBswLM+j96BPnIDgiVSMCoFHB9fOtewvxHehEnSR8itxEQ3aHaSIZRv3C8ffiWu+gO3mIpZABdt4ECgYEA3WeglEQLSooDSwBB7+L0B1GI8/TmpWEJGGC+tWWsWdbLgX8OAWDIvEvhMq3bTSkQy54mOW4JyG4XWf5dvHkQ4VcS6CdtU6GYIh+ufwNciPJZ9yHoEfDaE6zONqkkqyh5cf7iPrxZcjrfeWQ5/vOIGpJrXHUkgxsj1YLP1PoPyeECgYEAzpPfJioAwxrFaaHkxkoaaX2xtUn3fptOF4XzfvxHpaeiTjUtWcKHE6sjXlH5T7YRSPfyOBDNB5wWOHls/PLXRLGHpUJBWINquHO/dIeST7wUK3386xLuV+2p41fK/BvOKOpibcjKjfmVj0J+FaOZsG0hJEN9lGoUuvsg/gd7o58CgYEA0qbP34FGBOt+6pMaKTUT3Qq0dPgjomHKl4kkqc5Mx0VYZqMOHj2Jf63qW5+Ssb1Kn5Ce6bFKWYp1aUhcwv+lEeEYug0ZNaLf7keabHo0Ro/fDQUTmk5ADswxf0w6+SYPNmi9tdbae5aMHSFBFNN8QVviDhveW2ctFu3Y89ffwcECgYARFMMP2ctEVrNaH6vWBYyXinAmSF5xlo/nfAj9SAj4lpriEp2UXXRj2PPMucR+pdRaDz51ClaZuXtQ4iFz7PSF1pQbwxW6JuutIs0C6q7bbvbP/dPq8B7LIHi6tqivHfF3CqJm54JwKOIH/XyFd4iewPdLk1UP75GVQGyi9KVxiwKBgQDNfhUEE3/+y1S5pN2HYSJDNj56cn2Jme1900akcMXCUPdTlYMxszi7MTfuSAw9Ctz9V8YNrx6IcdXFjPyjVMJMRi716u8tQG05ZPiQXfYp1w9/jLkrEFR3euwxvLSPB92r/1QJI5onCWxgHvxPnx6haXpBJXTqHEApYDVgqzPQhw==";
    /// Its public half as JWK `n` (modulus, base64url); `e` is 65537.
    const N: &str = "sqlGtsp6ztQ1PrrWK6ry1e9S-PPyfNZR8PIN5txIRagCkiJMbymwNjzLXw2ksJRcSpyYSHb18evE_Xt4V_ZIIJs8e--Ke3Rn6lFCeeSKKShXlzV1pL6MZRC3L1a8_OfkdA-UQRSCP2C5UmWg-xhLoSKhr-yCTbrwzCPs1aKWv6MXaB1M3JPqJlqZcE_wxYs-37QA2mqlX1TQ1jp-LyT00yk27w1N29AC45TZHz_wM1GvhNM2ETxWRIY5zITC8zKgcErv2kj09hbSRr-hmxCBoT8HXQgbNWl_POEdMFyC1xGOqkXp5_2_M-vFh35pwgDLqpkbAofwQAsTP7HYg3Olvw";

    fn jwks() -> String {
        serde_json::json!({"keys": [{"kty": "RSA", "kid": "k1", "n": N, "e": "AQAB"}]}).to_string()
    }

    fn sign(kid: &str, body: serde_json::Value) -> String {
        let key = RsaKeyPair::from_der(&STANDARD.decode(PRIV).unwrap()).unwrap();
        let enc = |v: &serde_json::Value| URL_SAFE_NO_PAD.encode(v.to_string());
        let h = enc(&serde_json::json!({"alg": "RS256", "kid": kid, "typ": "JWT"}));
        let b = enc(&body);
        let mut sig = vec![0u8; key.public().modulus_len()];
        key.sign(
            &RSA_PKCS1_SHA256,
            &ring::rand::SystemRandom::new(),
            format!("{h}.{b}").as_bytes(),
            &mut sig,
        )
        .unwrap();
        format!("{h}.{b}.{}", URL_SAFE_NO_PAD.encode(sig))
    }

    /// A valid claims body with whatever `over` changes.
    fn body(over: serde_json::Value) -> serde_json::Value {
        let mut b = serde_json::json!({
            "iss": "https://accounts.google.com", "aud": "client-x",
            "exp": now() / 1000 + 3600,
            "email": "ana@example.com", "email_verified": true
        });
        for (k, v) in over.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    }

    struct FixedKeys(String);
    impl Keys for FixedKeys {
        fn jwks(&self) -> Result<String, String> {
            Ok(self.0.clone())
        }
    }

    fn google() -> GoogleClaims {
        GoogleClaims::new("client-x", Box::new(FixedKeys(jwks())))
    }

    /// RFC 7519 §4: a claims set that names a member twice is refused, not read as its last value.
    #[test]
    fn a_claim_named_twice_is_refused() {
        let twice = r#"{"iss":"https://accounts.google.com","aud":"client-x","exp":1,"email":"a@x.com","email":"b@x.com"}"#;
        assert!(decode::<Body>(&URL_SAFE_NO_PAD.encode(twice)).is_err());
        let once =
            r#"{"iss":"https://accounts.google.com","aud":"client-x","exp":1,"email":"a@x.com"}"#;
        assert_eq!(
            decode::<Body>(&URL_SAFE_NO_PAD.encode(once)).unwrap().email,
            "a@x.com"
        );
    }

    #[test]
    fn a_good_token_gives_its_email() {
        let g = google();
        assert_eq!(
            g.email_of(&sign("k1", body(serde_json::json!({}))))
                .unwrap(),
            "ana@example.com"
        );
    }

    #[test]
    fn everything_wrong_is_refused() {
        let g = google();
        for b in [
            serde_json::json!({"aud": "someone-else"}),
            serde_json::json!({"iss": "accounts.evil.com"}),
            serde_json::json!({"exp": now() / 1000 - 10}),
            serde_json::json!({"email_verified": false}),
            serde_json::json!({"email": ""}),
        ] {
            assert!(g.email_of(&sign("k1", body(b))).is_err());
        }
        // Forged: the real claims but a signature that is not the signing key's.
        let mut forged = sign(
            "k1",
            body(serde_json::json!({"email": "attacker@example.com"})),
        );
        let last = forged.pop().unwrap();
        forged.push(if last == 'A' { 'B' } else { 'A' });
        assert!(g.email_of(&forged).is_err());
        // Not a JWT at all, and a JWT with alg "none".
        assert!(g.email_of("not.a.jwt").is_err());
        let none = format!(
            "{}.{}.x",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"none","kid":"k1"}"#),
            URL_SAFE_NO_PAD.encode(body(serde_json::json!({})).to_string())
        );
        assert!(g.email_of(&none).is_err());
    }

    #[test]
    fn an_unknown_kid_refetches_once_a_minute() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        let fetches = Arc::new(AtomicU32::new(0));
        struct Counting(Arc<AtomicU32>);
        impl Keys for Counting {
            fn jwks(&self) -> Result<String, String> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Err("no keys today".into())
            }
        }
        let g = GoogleClaims::new("client-x", Box::new(Counting(fetches.clone())));
        let bad = sign("k2", body(serde_json::json!({})));
        assert!(g.email_of(&bad).is_err());
        assert!(g.email_of(&bad).is_err());
        assert_eq!(
            fetches.load(Ordering::Relaxed),
            1,
            "the second miss stays inside the minute"
        );
    }
}
