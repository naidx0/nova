//! Antigravity's plan quota, asked of Google the way the CLI itself does. Ported from T3 Code's
//! `makeAntigravityUsageProbe` (`apps/server/src/provider/antigravityUsageLimits.ts`, MIT, T3 Tools Inc.): find the
//! CLI's saved Google sign-in, then ask Cloud Code's `retrieveUserQuotaSummary` on the metered host first (daily for a
//! personal sign-in, prod for a business one), the other host second, and fall back to `fetchAvailableModels`.
//!
//! The token is read into memory for the one probe and sent only to Google's own hosts; it is never stored or logged.
//! The CLI's keychain entry (`gemini` / `antigravity`) is read only after the person pressed "Use my Antigravity
//! sign-in" ([`opt_in`]): a launch or the 5-minute probe never raises a macOS prompt on its own.

use std::path::{Path, PathBuf};

use seq_providers::models::{AgyAuth, LimitsAnswer};
use serde_json::{json, Value};

const DAILY: &str = "https://daily-cloudcode-pa.googleapis.com";
const PROD: &str = "https://cloudcode-pa.googleapis.com";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
/// A token closer than this to its expiry counts as expired (T3 Code's 60 s).
const EXPIRY_MARGIN_MS: i64 = 60_000;

/// One request to Google; the app's goes over https ([`HttpNet`]), a test's answers from a table. `body` is
/// `Body::None` for the one GET (userinfo); every other call is a POST.
pub trait AgyNet {
    fn call(
        &self,
        url: &str,
        bearer: Option<&str>,
        body: seq_http_bridge::Body,
    ) -> Result<Value, String>;
}

fn sha256_hex(text: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The Google account behind a token (T3 Code's `antigravityAccountFingerprint`): a hash of its userinfo id, so the
/// same person on two machines reads as one account. `fallback` when userinfo does not answer.
fn account_of(net: &dyn AgyNet, access: &str, fallback: String) -> String {
    net.call(USERINFO_URL, Some(access), seq_http_bridge::Body::None)
        .ok()
        .and_then(|v| v["id"].as_str().filter(|s| !s.is_empty()).map(String::from))
        .map_or(fallback, |id| sha256_hex(&format!("google-account\0{id}")))
}

/// A refreshed ACP access token, kept in memory only until it is due (T3 Code's `cached`).
struct Refreshed {
    key: String,
    account: String,
    access: String,
    expires_at: i64,
}

static REFRESHED: sequence_core::sync::Mutex<Option<Refreshed>> =
    sequence_core::sync::Mutex::new(None);

/// Where the CLI keeps what the probe reads: `~/.gemini` (its `settings.json` names the sign-in method) and the
/// CLI's profile folders that may hold `antigravity-acp/acp_token.json` or `antigravity-oauth-token`.
pub struct AgyDirs {
    pub gemini: PathBuf,
}

impl AgyDirs {
    pub fn of_home(home: &Path) -> AgyDirs {
        AgyDirs {
            gemini: home.join(".gemini"),
        }
    }

    /// The sign-in method the CLI was set to (`security.auth.selectedType`): `oauth-personal`, `oauth-business`,
    /// or an API key or Vertex method.
    pub fn auth_method(&self) -> Option<String> {
        let s = std::fs::read_to_string(self.gemini.join("settings.json")).ok()?;
        let v: Value = serde_json::from_str(&s).ok()?;
        v["security"]["auth"]["selectedType"]
            .as_str()
            .map(String::from)
    }

    fn acp_dirs(&self) -> [PathBuf; 2] {
        [
            self.gemini.join("antigravity-cli").join("antigravity-acp"),
            self.gemini.join("antigravity-acp"),
        ]
    }
}

/// Whether a probe may read the CLI's keychain entry.
pub enum Keychain<'a> {
    /// Not this account's to read (an account Nova holds, with its own home): no token file means signed out.
    Off,
    /// The CLI's default home, but the person has not opted in: the page offers the button.
    NotAsked,
    /// Opted in: read the entry with this.
    Read(&'a dyn Fn() -> Option<String>),
}

/// The file whose presence says the person let Nova read Antigravity's keychain entry. It holds no token.
fn opt_in_path(data: &Path) -> PathBuf {
    data.join("antigravity-keychain-opt-in")
}

/// Whether the person pressed "Use my Antigravity sign-in" on this computer.
pub fn opted_in(data: &Path) -> bool {
    opt_in_path(data).is_file()
}

/// Remembers the press (only that, never the token).
pub fn opt_in(data: &Path) -> std::io::Result<()> {
    std::fs::write(opt_in_path(data), "yes\n")
}

/// What a default-home probe may do with the keychain: read it with the real reader only when opted in.
pub fn keychain_for(opted: bool) -> Keychain<'static> {
    if opted {
        Keychain::Read(&read_real_keychain)
    } else {
        Keychain::NotAsked
    }
}

/// The CLI's go-keyring entry, through macOS's own `security` tool (which raises the allow-access prompt). Only
/// [`keychain_for`] hands this out; a test build never reads the real entry (`cfg(test)` here, seq-vault's test switch
/// for integration tests and crates downstream).
#[cfg(not(test))]
fn read_real_keychain() -> Option<String> {
    // A test build of any crate (seq-vault's test switch) never reads the person's keychain.
    if seq_vault::TEST_SWITCH {
        return None;
    }
    if !cfg!(target_os = "macos") {
        return None;
    }
    let mut c = std::process::Command::new("/usr/bin/security");
    c.args([
        "find-generic-password",
        "-s",
        "gemini",
        "-a",
        "antigravity",
        "-w",
    ])
    .stdin(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
    sequence_core::process::hide_console(&mut c);
    let out = c.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
fn read_real_keychain() -> Option<String> {
    panic!("a test never reads the real gemini/antigravity keychain entry")
}

/// The user agent the CLI's own hub sends (T3 Code's `antigravityUserAgent`).
pub fn user_agent() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        o => o,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        a => a,
    };
    format!("antigravity/hub/2.24.0 (aidev_client; os_type={os}; arch={arch}; cl=963137146)")
}

/// go-keyring's stored text: macOS entries carry a `go-keyring-base64:` or `go-keyring-encoded:` (hex) prefix.
pub fn decode_go_keyring(secret: &str) -> Option<String> {
    use base64::Engine;
    if let Some(b) = secret.strip_prefix("go-keyring-base64:") {
        return base64::engine::general_purpose::STANDARD
            .decode(b.trim())
            .ok()
            .and_then(|v| String::from_utf8(v).ok());
    }
    if let Some(h) = secret.strip_prefix("go-keyring-encoded:") {
        let h = h.trim();
        let bytes: Option<Vec<u8>> = (0..h.len())
            .step_by(2)
            .map(|i| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()))
            .collect();
        return bytes.and_then(|v| String::from_utf8(v).ok());
    }
    Some(secret.to_string())
}

/// A CLI token (`{"token":{"access_token","expiry","refresh_token"}}`): its access token and the account fallback
/// (a hash of its refresh token), or `Err(Expired)` when it is past due.
fn cli_access(text: &str, now: i64) -> Result<(String, String), AgyAuth> {
    let v: Value = serde_json::from_str(text).map_err(|_| AgyAuth::SignedOut)?;
    let t = &v["token"];
    let access = t["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or(AgyAuth::SignedOut)?;
    let expiry = t["expiry"]
        .as_str()
        .and_then(|e| e.parse::<jiff::Timestamp>().ok())
        .map(|t| t.as_millisecond());
    let seed = t["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(access);
    match expiry {
        Some(e) if e > now + EXPIRY_MARGIN_MS => Ok((
            access.to_string(),
            sha256_hex(&format!("antigravity-cli\0{seed}")),
        )),
        _ => Err(AgyAuth::Expired),
    }
}

/// Asks for one account's quota. Token order: the ACP runtime's `acp_token.json`, the CLI's `antigravity-oauth-token`
/// file, then the keychain entry when `keychain` allows it.
pub fn probe(dirs: &AgyDirs, net: &dyn AgyNet, keychain: Keychain, now: i64) -> LimitsAnswer {
    let empty = |auth| LimitsAnswer::Antigravity {
        auth,
        account: None,
        summaries: vec![],
        models: vec![],
    };
    let method = dirs
        .auth_method()
        .unwrap_or_else(|| "oauth-personal".into());
    let endpoints = match method.as_str() {
        "oauth-personal" => [DAILY, PROD],
        "oauth-business" => [PROD, DAILY],
        _ => return empty(AgyAuth::NotGoogle),
    };
    let mut project: Option<String> = None;
    let acp = dirs.acp_dirs();
    let token_file = acp
        .iter()
        .map(|d| d.join("acp_token.json"))
        .find(|p| p.is_file());
    let (access, account) = if let Some(path) = token_file {
        // The ACP runtime's own token: an OAuth client and a refresh token, renewed here.
        let Some(t) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        else {
            return empty(AgyAuth::SignedOut);
        };
        let field = |k: &str| t[k].as_str().filter(|s| !s.is_empty()).map(String::from);
        let (Some(id), Some(secret), Some(refresh)) = (
            field("client_id"),
            field("client_secret"),
            field("refresh_token"),
        ) else {
            return empty(AgyAuth::SignedOut);
        };
        project = field("project_id");
        let key = sha256_hex(&format!(
            "{id}\0{refresh}\0{}",
            project.as_deref().unwrap_or("")
        ));
        let mut cache = REFRESHED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cache
            .as_ref()
            .filter(|c| c.key == key && c.expires_at > now + EXPIRY_MARGIN_MS)
        {
            (c.access.clone(), c.account.clone())
        } else {
            *cache = None;
            let form = vec![
                ("client_id".to_string(), id),
                ("client_secret".to_string(), secret),
                ("refresh_token".to_string(), refresh),
                ("grant_type".to_string(), "refresh_token".to_string()),
            ];
            let (access, expires_in) =
                match net.call(TOKEN_URL, None, seq_http_bridge::Body::Form(form)) {
                    Ok(r) => match r["access_token"].as_str() {
                        Some(a) if !a.is_empty() => {
                            (a.to_string(), r["expires_in"].as_i64().unwrap_or(0))
                        }
                        _ => return empty(AgyAuth::Expired),
                    },
                    Err(_) => return empty(AgyAuth::Expired),
                };
            // Google account ids merge accounts across machines; refresh tokens differ per machine.
            let account = account_of(net, &access, key.clone());
            *cache = Some(Refreshed {
                key,
                account: account.clone(),
                access: access.clone(),
                expires_at: now + expires_in * 1000,
            });
            (access, account)
        }
    } else {
        // The 1.5.x CLI keeps its file in its own folder; an ACP profile keeps it beside `acp_token.json`.
        let stored = std::iter::once(dirs.gemini.join("antigravity-cli"))
            .chain(acp.iter().cloned())
            .map(|d| d.join("antigravity-oauth-token"))
            .find_map(|p| std::fs::read_to_string(p).ok());
        let stored = match (stored, keychain) {
            (Some(s), _) => s,
            (None, Keychain::Read(read)) => match read().and_then(|s| decode_go_keyring(&s)) {
                Some(s) => s,
                None => return empty(AgyAuth::SignedOut),
            },
            (None, Keychain::NotAsked) => return empty(AgyAuth::NeedsKeychain),
            (None, Keychain::Off) => return empty(AgyAuth::SignedOut),
        };
        match cli_access(&stored, now) {
            Ok((access, fallback)) => {
                let account = account_of(net, &access, fallback);
                (access, account)
            }
            Err(why) => return empty(why),
        }
    };
    let ask = |op: &str| -> Vec<Value> {
        let body = project
            .as_ref()
            .map_or(json!({}), |p| json!({ "project": p }));
        endpoints
            .iter()
            .filter_map(|e| {
                net.call(
                    &format!("{e}/v1internal:{op}"),
                    Some(&access),
                    seq_http_bridge::Body::Json(body.clone()),
                )
                .ok()
            })
            .collect()
    };
    let summaries = ask("retrieveUserQuotaSummary");
    let has_buckets = summaries.iter().any(|s| {
        s["buckets"].as_array().is_some_and(|b| !b.is_empty())
            || s["groups"].as_array().is_some_and(|g| {
                g.iter()
                    .any(|g| g["buckets"].as_array().is_some_and(|b| !b.is_empty()))
            })
    });
    let models = if has_buckets {
        vec![]
    } else {
        ask("fetchAvailableModels")
    };
    LimitsAnswer::Antigravity {
        auth: AgyAuth::Ok,
        account: Some(account),
        summaries,
        models,
    }
}

/// Gemini CLI's plan quota, asked of Code Assist the way the CLI's `/stats` does: its saved Google sign-in
/// (`oauth_creds.json` in its `.gemini` folder), `loadCodeAssist` for the project it runs under, then
/// `retrieveUserQuota`. The token is read for this one probe and sent only to Google; it is not refreshed here (that
/// would need the CLI's OAuth client), so an expired one waits for the CLI's next run to renew it.
pub fn gemini_probe(dir: &Path, net: &dyn AgyNet, now: i64) -> LimitsAnswer {
    let empty = |auth| LimitsAnswer::Gemini {
        auth,
        account: None,
        quotas: vec![],
    };
    let dirs = AgyDirs {
        gemini: dir.to_path_buf(),
    };
    if !matches!(
        dirs.auth_method().as_deref(),
        None | Some("oauth-personal") | Some("login-with-google")
    ) {
        return empty(AgyAuth::NotGoogle);
    }
    let Some(creds) = std::fs::read_to_string(dir.join("oauth_creds.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
    else {
        return empty(AgyAuth::SignedOut);
    };
    let Some(access) = creds["access_token"].as_str().filter(|s| !s.is_empty()) else {
        return empty(AgyAuth::SignedOut);
    };
    if creds["expiry_date"]
        .as_i64()
        .is_some_and(|e| e <= now + EXPIRY_MARGIN_MS)
    {
        return empty(AgyAuth::Expired);
    }
    let seed = creds["refresh_token"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(access);
    let account = account_of(net, access, sha256_hex(&format!("gemini-cli\0{seed}")));
    let call = |op: &str, body: Value| {
        net.call(
            &format!("{PROD}/v1internal:{op}"),
            Some(access),
            seq_http_bridge::Body::Json(body),
        )
    };
    let loaded = call(
        "loadCodeAssist",
        json!({ "metadata": { "ideType": "IDE_UNSPECIFIED", "platform": "PLATFORM_UNSPECIFIED", "pluginType": "GEMINI" } }),
    )
    .unwrap_or(Value::Null);
    let p = &loaded["cloudaicompanionProject"];
    let project = p
        .as_str()
        .or_else(|| p["id"].as_str())
        .filter(|s| !s.is_empty());
    let body = project.map_or(json!({}), |p| json!({ "project": p }));
    LimitsAnswer::Gemini {
        auth: AgyAuth::Ok,
        account: Some(account),
        quotas: call("retrieveUserQuota", body).into_iter().collect(),
    }
}

/// A fixture Gemini CLI sign-in: `<dir>/oauth_creds.json`, the shape the CLI writes.
#[cfg(test)]
pub(crate) fn plant_gemini_creds(dir: &Path, access: &str, expiry_ms: i64) {
    std::fs::create_dir_all(dir).unwrap();
    let c = json!({ "access_token": access, "refresh_token": "fixture-refresh", "expiry_date": expiry_ms });
    std::fs::write(dir.join("oauth_creds.json"), c.to_string()).unwrap();
}

/// The real network: one https call on the app's runtime, 10 s each (T3 Code's per-request deadline).
pub struct HttpNet;

impl AgyNet for HttpNet {
    fn call(
        &self,
        url: &str,
        bearer: Option<&str>,
        body: seq_http_bridge::Body,
    ) -> Result<Value, String> {
        let (url, bearer) = (url.to_string(), bearer.map(String::from));
        let ua = user_agent();
        let (tx, rx) = std::sync::mpsc::channel();
        crate::rt::spawn(async move {
            let post = !matches!(body, seq_http_bridge::Body::None);
            let r = seq_http_bridge::call_json(
                post,
                &url,
                bearer.as_deref(),
                &[("User-Agent", ua.as_str())],
                body,
                std::time::Duration::from_secs(10),
            )
            .await;
            let _ = tx.send(r);
        });
        rx.recv()
            .map_err(|_| "the request never answered".to_string())?
    }
}

/// A test's Google: answers by URL suffix, records each call's bearer. Never a real account.
#[cfg(test)]
pub(crate) struct StubNet {
    answers: Vec<(&'static str, Value)>,
    seen: sequence_core::sync::Mutex<Vec<Option<String>>>,
}

#[cfg(test)]
impl StubNet {
    pub(crate) fn new(answers: Vec<(&'static str, Value)>) -> StubNet {
        StubNet {
            answers,
            seen: Default::default(),
        }
    }

    pub(crate) fn bearers(&self) -> Vec<Option<String>> {
        self.seen.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl AgyNet for StubNet {
    fn call(
        &self,
        url: &str,
        bearer: Option<&str>,
        _body: seq_http_bridge::Body,
    ) -> Result<Value, String> {
        self.seen.lock().unwrap().push(bearer.map(String::from));
        self.answers
            .iter()
            .find(|(u, _)| url.ends_with(u))
            .map(|(_, a)| a.clone())
            .ok_or_else(|| "404".into())
    }
}

/// A fixture sign-in where agy 1.5 writes it under file storage: `<profile>/antigravity-acp/antigravity-oauth-token`.
#[cfg(test)]
pub(crate) fn plant_profile_token(profile: &Path, access: &str, expiry_ms: i64) {
    let d = profile.join("antigravity-acp");
    std::fs::create_dir_all(&d).unwrap();
    let at = jiff::Timestamp::from_millisecond(expiry_ms).unwrap();
    let t = json!({ "token": { "access_token": access, "expiry": at.to_string() } });
    std::fs::write(d.join("antigravity-oauth-token"), t.to_string()).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Answers by URL; records each call's URL and bearer.
    struct Table {
        answers: Vec<(&'static str, Result<Value, String>)>,
        seen: RefCell<Vec<(String, Option<String>)>>,
    }

    impl AgyNet for Table {
        fn call(
            &self,
            url: &str,
            bearer: Option<&str>,
            _body: seq_http_bridge::Body,
        ) -> Result<Value, String> {
            self.seen
                .borrow_mut()
                .push((url.to_string(), bearer.map(String::from)));
            self.answers
                .iter()
                .find(|(u, _)| url.ends_with(u))
                .map(|(_, a)| a.clone())
                .unwrap_or(Err("404".into()))
        }
    }

    fn dirs(tag: &str, method: Option<&str>) -> AgyDirs {
        let d = std::env::temp_dir().join(format!("seqs-agy-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("antigravity-cli")).unwrap();
        if let Some(m) = method {
            std::fs::write(
                d.join("settings.json"),
                json!({ "security": { "auth": { "selectedType": m } } }).to_string(),
            )
            .unwrap();
        }
        AgyDirs { gemini: d }
    }

    fn token(expiry_ms: i64) -> String {
        let at = jiff::Timestamp::from_millisecond(expiry_ms).unwrap();
        json!({ "token": { "access_token": "tok-1", "expiry": at.to_string() } }).to_string()
    }

    const NOW: i64 = 1_795_000_000_000;

    /// A personal sign-in kept in the keyring: userinfo names the Google account, the daily host is asked first with
    /// the CLI's token, and its summary comes back; a fresh usage.db then holds the windows.
    #[test]
    fn a_keyring_sign_in_reads_the_daily_host_first() {
        let d = dirs("keyring", Some("oauth-personal"));
        let summary = json!({ "buckets": [{ "bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.5, "description": "x" }] });
        let net = Table {
            answers: vec![
                ("oauth2/v2/userinfo", Ok(json!({ "id": "1234" }))),
                (
                    "daily-cloudcode-pa.googleapis.com/v1internal:retrieveUserQuotaSummary",
                    Ok(summary),
                ),
            ],
            seen: RefCell::default(),
        };
        let encoded = {
            use base64::Engine;
            format!(
                "go-keyring-base64:{}",
                base64::engine::general_purpose::STANDARD.encode(token(NOW + 3_600_000))
            )
        };
        let read = || Some(encoded.clone());
        let got = probe(&d, &net, Keychain::Read(&read), NOW);
        let LimitsAnswer::Antigravity {
            auth,
            account,
            summaries,
            models,
        } = got
        else {
            panic!("antigravity")
        };
        assert_eq!(auth, AgyAuth::Ok);
        assert_eq!(account, Some(sha256_hex("google-account\u{0}1234")));
        assert_eq!(summaries.len(), 1);
        assert!(
            models.is_empty(),
            "a summary with buckets needs no models call"
        );
        let seen = net.seen.borrow();
        assert_eq!(seen[0].0, USERINFO_URL);
        assert!(
            seen[1].0.starts_with(DAILY) && seen[2].0.starts_with(PROD),
            "{seen:?}"
        );
        assert!(seen.iter().all(|(_, b)| b.as_deref() == Some("tok-1")));
        let u = seq_usage::Usage::open(d.gemini.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
        assert_eq!(
            u.ingest_antigravity(&summaries, &models, "default-antigravity", NOW)
                .unwrap()
                .len(),
            1
        );
    }

    /// The 1.5.x CLI's own file (`~/.gemini/antigravity-cli/antigravity-oauth-token`) is read before the keychain,
    /// so a person whose CLI keeps that file needs no press; userinfo not answering hashes its refresh token.
    #[test]
    fn the_cli_token_file_needs_no_keychain() {
        let d = dirs("clifile", Some("oauth-personal"));
        let t = json!({ "token": { "access_token": "tok-2", "refresh_token": "rt", "expiry": jiff::Timestamp::from_millisecond(NOW + 3_600_000).unwrap().to_string() } });
        std::fs::write(
            d.gemini
                .join("antigravity-cli")
                .join("antigravity-oauth-token"),
            t.to_string(),
        )
        .unwrap();
        let net = Table {
            answers: vec![(
                "retrieveUserQuotaSummary",
                Ok(json!({ "buckets": [{ "bucketId": "b" }] })),
            )],
            seen: RefCell::default(),
        };
        let LimitsAnswer::Antigravity { auth, account, .. } =
            probe(&d, &net, Keychain::NotAsked, NOW)
        else {
            panic!("antigravity")
        };
        assert_eq!(auth, AgyAuth::Ok);
        assert_eq!(account, Some(sha256_hex("antigravity-cli\u{0}rt")));
        assert!(net
            .seen
            .borrow()
            .iter()
            .all(|(_, b)| b.as_deref() == Some("tok-2")));
    }

    /// No sign-in at all, an expired one, and a non-Google method each stop before any quota is asked.
    #[test]
    fn no_quota_is_asked_without_a_live_google_sign_in() {
        let net = Table {
            answers: vec![],
            seen: RefCell::default(),
        };
        let auth = |a: LimitsAnswer| match a {
            LimitsAnswer::Antigravity { auth, .. } => auth,
            _ => panic!("antigravity"),
        };
        let none = || None;
        assert_eq!(
            auth(probe(&dirs("none", None), &net, Keychain::Read(&none), NOW)),
            AgyAuth::SignedOut
        );
        assert_eq!(
            auth(probe(&dirs("held", None), &net, Keychain::Off, NOW)),
            AgyAuth::SignedOut
        );
        assert_eq!(
            auth(probe(&dirs("ask", None), &net, Keychain::NotAsked, NOW)),
            AgyAuth::NeedsKeychain,
            "the page offers the button"
        );
        let old = token(NOW + 30_000);
        let read_old = || Some(old.clone());
        assert_eq!(
            auth(probe(
                &dirs("old", Some("oauth-personal")),
                &net,
                Keychain::Read(&read_old),
                NOW
            )),
            AgyAuth::Expired
        );
        assert_eq!(
            auth(probe(
                &dirs("key", Some("gemini-api-key")),
                &net,
                Keychain::NotAsked,
                NOW
            )),
            AgyAuth::NotGoogle
        );
        assert!(net.seen.borrow().is_empty(), "nothing was sent");
    }

    /// The ACP runtime's token file is refreshed with its own client, its project goes in the body, and with no
    /// summary buckets the models answer is asked for. Userinfo not answering keeps the token's own hash as the
    /// account, and the next probe reuses the refreshed token until it is due.
    #[test]
    fn an_acp_token_is_refreshed_and_falls_back_to_models() {
        let d = dirs("acp", Some("oauth-business"));
        let acp = d.gemini.join("antigravity-cli").join("antigravity-acp");
        std::fs::create_dir_all(&acp).unwrap();
        std::fs::write(acp.join("acp_token.json"), json!({ "client_id": "c", "client_secret": "s", "refresh_token": "r", "project_id": "p" }).to_string()).unwrap();
        let net = Table {
            answers: vec![
                (
                    "oauth2.googleapis.com/token",
                    Ok(json!({ "access_token": "fresh", "expires_in": 3600 })),
                ),
                ("retrieveUserQuotaSummary", Ok(json!({ "groups": [] }))),
                ("fetchAvailableModels", Ok(json!({ "models": {} }))),
            ],
            seen: RefCell::default(),
        };
        let run = |now| {
            probe(
                &d,
                &net,
                Keychain::Read(&|| panic!("the keyring is not read when a token file exists")),
                now,
            )
        };
        let LimitsAnswer::Antigravity {
            auth,
            account,
            models,
            ..
        } = run(NOW)
        else {
            panic!("antigravity")
        };
        assert_eq!(auth, AgyAuth::Ok);
        assert_eq!(account, Some(sha256_hex("c\u{0}r\u{0}p")));
        assert_eq!(models.len(), 2);
        {
            let seen = net.seen.borrow();
            assert_eq!(seen[0].0, TOKEN_URL);
            assert_eq!(seen[1].0, USERINFO_URL);
            assert!(
                seen[2].0.starts_with(PROD),
                "business asks prod first: {seen:?}"
            );
            assert!(seen[1..].iter().all(|(_, b)| b.as_deref() == Some("fresh")));
        }
        let before = net.seen.borrow().len();
        run(NOW + 60_000);
        let seen = net.seen.borrow();
        assert!(
            seen[before..]
                .iter()
                .all(|(u, _)| u != TOKEN_URL && u != USERINFO_URL),
            "a live refreshed token is reused: {seen:?}"
        );
        drop(seen);
        run(NOW + 3_600_000);
        assert!(
            net.seen.borrow()[before..]
                .iter()
                .any(|(u, _)| u == TOKEN_URL),
            "a due one is refreshed again"
        );
    }

    /// The real keychain reader is reachable only through `keychain_for(true)`, the opted-in path: not opted in hands
    /// out no reader, the opt-in is a file that holds no token, and no other code names the reader.
    #[test]
    fn the_real_keychain_is_read_only_after_the_person_opts_in() {
        assert!(matches!(keychain_for(false), Keychain::NotAsked));
        assert!(matches!(keychain_for(true), Keychain::Read(_)));
        let d = std::env::temp_dir().join(format!("seqs-agy-optin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(!opted_in(&d));
        opt_in(&d).unwrap();
        assert!(opted_in(&d));
        assert_eq!(
            std::fs::read_to_string(opt_in_path(&d)).unwrap(),
            "yes\n",
            "the flag, never the token"
        );
        let src = include_str!("antigravity_limits.rs");
        let body = &src[..src.find("mod tests {").expect("the tests module")];
        let named: Vec<&str> = body
            .lines()
            .filter(|l| l.contains("read_real_keychain"))
            .map(str::trim)
            .collect();
        assert_eq!(
            named,
            [
                "Keychain::Read(&read_real_keychain)",
                "fn read_real_keychain() -> Option<String> {",
                "fn read_real_keychain() -> Option<String> {"
            ],
            "used only inside keychain_for"
        );
        // Outside `cfg(test)` (seq-shell's integration tests, crates downstream) a build with seq-vault's test switch
        // refuses before it runs `security`: `cfg(not(test))` alone holds only for this crate's own unit tests.
        let real = &body[body
            .find("#[cfg(not(test))]\nfn read_real_keychain")
            .expect("the real reader")..];
        let refuse = real
            .find("if seq_vault::TEST_SWITCH {")
            .expect("a test-switch refusal");
        assert!(
            refuse < real.find("/usr/bin/security").unwrap(),
            "the refusal comes before the keychain tool"
        );
        let shell = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for f in std::fs::read_dir(&shell).unwrap().flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "rs")
                && p.file_name().is_some_and(|n| n != "antigravity_limits.rs")
            {
                let text = std::fs::read_to_string(&p).unwrap();
                assert!(
                    !text.contains("read_real_keychain"),
                    "{} names the real reader",
                    p.display()
                );
                assert!(
                    !text.contains("find-generic-password"),
                    "{} reads the keychain",
                    p.display()
                );
            }
        }
    }

    #[test]
    fn go_keyring_prefixes_decode() {
        assert_eq!(
            decode_go_keyring("go-keyring-encoded:6869").as_deref(),
            Some("hi")
        );
        assert_eq!(
            decode_go_keyring("go-keyring-base64:aGk=").as_deref(),
            Some("hi")
        );
        assert_eq!(decode_go_keyring("plain").as_deref(), Some("plain"));
    }
}
