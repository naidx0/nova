//! Settings > Source control, "Nova GitHub App": signing in to github.com with Nova's own GitHub App through GitHub's
//! device flow, ported from T3 Code's `GitHubAppSignIn.ts` (packages/source-control-github/src/server, MIT, T3 Tools
//! Inc.). `start` asks GitHub for a code the person enters on github.com; `wait` polls until they approve it (or deny
//! it, or it expires, or Cancel); the session (a user token that expires, and the refresh token that renews it with the
//! client id alone: the app has no client secret) is kept in the OS credential store and nowhere else: never a file, a
//! setting or a log. `token` hands Nova's own gh runs for github.com a live token (`worktree::set_app_token_source`),
//! refreshing it when it is about to expire; Sign out deletes the session. A debug run (a test profile) never reaches
//! github.com: the real calls go through [`Site`], which refuses them there.
//!
//! The client id is public and ships as the default; `SEQUENCE_GITHUB_APP_CLIENT_ID` overrides it.

use seq_accounts::oauth::mcp::{Failed, Fetch};
use seq_vault::{Store, VaultError};
use sequence_core::sync::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// The Nova GitHub App's client id (public: device flow, no client secret).
pub const CLIENT_ID: &str = "Iv23liPb7yX6H2UXOM8P";
/// The environment variable that overrides [`CLIENT_ID`].
pub const CLIENT_ID_VAR: &str = "SEQUENCE_GITHUB_APP_CLIENT_ID";
/// The one host the app signs in to.
pub const HOST: &str = "github.com";
/// Where the person sees and revokes the apps they authorized.
pub const MANAGE_URL: &str = "https://github.com/settings/apps/authorizations";
/// Where the person installs the app on an account or organization (T3 Code's install link; the app's public slug is
/// `sequence-nova`).
pub const INSTALL_URL: &str = "https://github.com/apps/sequence-nova/installations/new";
/// The session's place in the credential store.
const VAULT_ID: &str = "github-app";
const VAULT_KEY: &str = "session";
/// A token this close to its expiry is renewed first.
const RENEW_EARLY_MS: u64 = 60_000;

/// The client id in force: the override when it is set and not blank, else [`CLIENT_ID`].
pub fn client_id() -> String {
    std::env::var(CLIENT_ID_VAR)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| CLIENT_ID.to_string())
}

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A signed-in session. Its `Debug` never prints a token.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    access: String,
    access_expires_ms: Option<u64>,
    refresh: Option<String>,
    refresh_expires_ms: Option<u64>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("access", &"<hidden>")
            .field("access_expires_ms", &self.access_expires_ms)
            .field("refresh", &self.refresh.as_ref().map(|_| "<hidden>"))
            .field("refresh_expires_ms", &self.refresh_expires_ms)
            .finish()
    }
}

/// GitHub's answer at `/login/oauth/access_token` (a token, or an `error` while the person has not approved).
#[derive(Deserialize, Default)]
struct TokenResponse {
    access_token: Option<String>,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
    refresh_token_expires_in: Option<u64>,
    interval: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

/// GitHub's answer at `/login/device/code`.
#[derive(Deserialize, Default)]
struct CodeResponse {
    device_code: Option<String>,
    user_code: Option<String>,
    verification_uri: Option<String>,
    expires_in: Option<u64>,
    interval: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
}

/// A started sign-in: the code the person enters at `verification_uri`, and when it stops working.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    pub user_code: String,
    pub verification_uri: String,
    pub expires_at_ms: u64,
    device_code: String,
    interval_s: u64,
}

impl std::fmt::Debug for Prompt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prompt")
            .field("user_code", &self.user_code)
            .field("verification_uri", &self.verification_uri)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

impl Prompt {
    /// A prompt for the Settings scenes: a code and its lifetime, with nothing behind it.
    pub fn sample(user_code: &str, lifetime_ms: u64) -> Prompt {
        Prompt {
            user_code: user_code.into(),
            verification_uri: "https://github.com/login/device".into(),
            expires_at_ms: now_ms() + lifetime_ms,
            device_code: String::new(),
            interval_s: 5,
        }
    }
}

fn encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// How a call's reason starts when GitHub's answer never came (the network, or GitHub itself, not reached).
const UNREACHED: &str = "Could not reach GitHub";
/// An answer that was not GitHub's JSON (a captive portal, a proxy's page).
const UNREADABLE: &str = "GitHub answered something Nova could not read.";
/// A run that may not reach github.com ([`Site`]).
const NEVER_HERE: &str = "A test profile never reaches GitHub.";

/// Whether a sign-in that did not start for `why` may start later as it is: GitHub was not reached, or what came back
/// was not its answer. Never for a run that may not reach GitHub, or an answer GitHub gave.
pub fn may_start_later(why: &str) -> bool {
    (why.starts_with(UNREACHED) || why == UNREADABLE) && !why.contains(NEVER_HERE)
}

fn post<T: for<'de> Deserialize<'de>>(
    fetch: &dyn Fetch,
    path: &str,
    pairs: &[(&str, &str)],
) -> Result<T, String> {
    let body = fetch
        .post_form(&format!("https://{HOST}{path}"), &form(pairs))
        .map_err(|e: Failed| format!("{UNREACHED}: {e}"))?;
    serde_json::from_str(&body).map_err(|_| UNREADABLE.to_string())
}

fn session_from(now: u64, r: &TokenResponse, access: String) -> Session {
    Session {
        access,
        access_expires_ms: r.expires_in.map(|s| now + s * 1000),
        refresh: r.refresh_token.clone(),
        refresh_expires_ms: r.refresh_token_expires_in.map(|s| now + s * 1000),
    }
}

/// Asks GitHub for a device code (T3's `start`). Refuses a verification address that is not on github.com, so the app
/// never opens a page an answer chose.
pub fn start(fetch: &dyn Fetch, client_id: &str, now: u64) -> Result<Prompt, String> {
    let r: CodeResponse = post(fetch, "/login/device/code", &[("client_id", client_id)])?;
    let (Some(device_code), Some(user_code), Some(uri), Some(expires_in)) =
        (r.device_code, r.user_code, r.verification_uri, r.expires_in)
    else {
        return Err(r.error_description.unwrap_or_else(|| {
            format!(
                "GitHub would not start the sign-in ({}).",
                r.error.as_deref().unwrap_or("no reason given")
            )
        }));
    };
    if !uri.starts_with("https://github.com/") {
        return Err("GitHub's answer pointed somewhere other than github.com.".into());
    }
    Ok(Prompt {
        user_code,
        verification_uri: uri,
        expires_at_ms: now.saturating_add(expires_in.min(3600) * 1000),
        device_code,
        interval_s: r.interval.unwrap_or(5).max(1),
    })
}

/// One poll's outcome.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Done(Session),
    /// Not yet: poll again after this many seconds.
    Again(u64),
    Failed(String),
}

/// Asks once whether the person approved the code (T3's `poll` body).
pub fn poll_once(
    fetch: &dyn Fetch,
    client_id: &str,
    prompt: &Prompt,
    interval_s: u64,
    now: u64,
) -> Step {
    let r: TokenResponse = match post(
        fetch,
        "/login/oauth/access_token",
        &[
            ("client_id", client_id),
            ("device_code", &prompt.device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ],
    ) {
        Ok(r) => r,
        // A dropped poll is tried again on the next tick; the code stays good until it expires.
        Err(_) => return Step::Again(interval_s),
    };
    if let Some(access) = r.access_token.clone() {
        return Step::Done(session_from(now, &r, access));
    }
    match r.error.as_deref() {
        Some("authorization_pending") => Step::Again(interval_s),
        Some("slow_down") => Step::Again(r.interval.unwrap_or(interval_s + 5)),
        Some("expired_token") => Step::Failed(EXPIRED.into()),
        Some("access_denied") => Step::Failed("The sign-in was cancelled on GitHub.".into()),
        other => Step::Failed(r.error_description.unwrap_or_else(|| {
            format!(
                "GitHub refused the sign-in ({}).",
                other.unwrap_or("no reason given")
            )
        })),
    }
}

pub const EXPIRED: &str = "The sign-in code expired. Start again.";
pub const CANCELLED: &str = "The sign-in was cancelled.";

/// Polls until the person approves (the session is then saved), denies, the code expires, or `cancel` is set.
/// `sleep` waits that many seconds (a test passes one that does not); `now` reads the clock.
pub fn wait(
    fetch: &dyn Fetch,
    store: &dyn Store,
    client_id: &str,
    prompt: &Prompt,
    cancel: &AtomicBool,
    sleep: &dyn Fn(u64),
    now: &dyn Fn() -> u64,
) -> Result<(), String> {
    let mut interval = prompt.interval_s;
    loop {
        sleep(interval);
        if cancel.load(Ordering::SeqCst) {
            return Err(CANCELLED.into());
        }
        let t = now();
        if t >= prompt.expires_at_ms {
            return Err(EXPIRED.into());
        }
        match poll_once(fetch, client_id, prompt, interval, t) {
            Step::Again(i) => interval = i.max(1),
            Step::Failed(why) => return Err(why),
            Step::Done(s) => {
                // A Cancel that landed while the last poll was out wins: nothing is kept.
                if cancel.load(Ordering::SeqCst) {
                    return Err(CANCELLED.into());
                }
                return save(store, &s)
                    .map_err(|e| format!("Nova could not keep the sign-in: {e}"));
            }
        }
    }
}

/// [`Open::wait`] with no code open.
pub const NOT_OPEN: &str = "No GitHub sign-in is open.";

/// The sign-in Connectors > GitHub has open: its code and the flag its Cancel sets. One at a time.
#[derive(Default)]
pub struct Open {
    slot: Mutex<Slot>,
    woken: Condvar,
}
type Slot = Option<(Prompt, Arc<AtomicBool>)>;

/// Closes the open sign-in when dropped: the bridge holds one for as long as its window is connected.
pub struct Closes<'a>(&'a Open);

impl Drop for Closes<'_> {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl Open {
    pub const fn new() -> Open {
        Open {
            slot: Mutex::new(None),
            woken: Condvar::new(),
        }
    }

    /// Waits `secs` between polls, or less: Cancel and a newer code set `stop` and wake it at once.
    pub fn nap(&self, secs: u64, stop: &AtomicBool) {
        let slot = self.slot();
        let secs = std::time::Duration::from_secs(secs);
        let _ = self
            .woken
            .wait_timeout_while(slot, secs, |_| !stop.load(Ordering::SeqCst));
    }

    /// A code for the person to enter on GitHub, or `None` when a session is kept already (GitHub connects on it as it
    /// is). A newer code ends the wait of the one it replaces.
    pub fn start(
        &self,
        store: &dyn Store,
        fetch: &dyn Fetch,
        client_id: &str,
        now: u64,
    ) -> Result<Option<Prompt>, String> {
        if signed_in(store) {
            self.cancel();
            return Ok(None);
        }
        let p = start(fetch, client_id, now)?;
        self.close(Some((p.clone(), Arc::default())));
        Ok(Some(p))
    }

    /// [`wait`] on the open code; it is closed when the wait ends, unless a newer code replaced it.
    pub fn wait(
        &self,
        store: &dyn Store,
        fetch: &dyn Fetch,
        client_id: &str,
        sleep: &dyn Fn(u64, &AtomicBool),
        now: &dyn Fn() -> u64,
    ) -> Result<(), String> {
        let (prompt, cancel) = self.slot().clone().ok_or(NOT_OPEN)?;
        let nap = |s| sleep(s, &cancel);
        let r = wait(fetch, store, client_id, &prompt, &cancel, &nap, now);
        let mut slot = self.slot();
        if slot.as_ref().is_some_and(|(_, c)| Arc::ptr_eq(c, &cancel)) {
            *slot = None;
        }
        r
    }

    /// Cancel: the open code's wait ends and keeps nothing. False when none is open.
    pub fn cancel(&self) -> bool {
        self.close(None)
    }

    /// Puts `next` in the slot and ends the wait of the code it held, if any. The flag is set under the lock, so a
    /// wait between polls cannot miss the wake.
    fn close(&self, next: Slot) -> bool {
        let mut slot = self.slot();
        let old = std::mem::replace(&mut *slot, next);
        if let Some((_, stop)) = &old {
            stop.store(true, Ordering::SeqCst);
        }
        drop(slot);
        self.woken.notify_all();
        old.is_some()
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// github.com through the system curl: what the app and `seq-node` sign in and renew with. A debug run (a test profile,
/// `seq_vault::backend` other than the OS store) never reaches the real site: each call is refused with a clear error
/// before curl runs, so in a test world only a fake GitHub a test passes in answers.
pub struct Site {
    refused: Option<String>,
}

impl Site {
    /// For this process's credential backend.
    pub fn here() -> Site {
        Site::on(&seq_vault::backend())
    }

    pub(crate) fn on(backend: &seq_vault::Backend) -> Site {
        let debug = !matches!(backend, seq_vault::Backend::Os);
        Site {
            refused: debug.then(|| NEVER_HERE.to_string()),
        }
    }

    /// Whether this run may reach the real github.com: one rule for the sign-in and the gist calls.
    pub(crate) fn reaches_github(&self) -> bool {
        self.refused.is_none()
    }

    fn gate(&self) -> Result<(), Failed> {
        self.refused
            .clone()
            .map_or(Ok(()), |why| Err(Failed::Other(why)))
    }
}

impl Fetch for Site {
    fn get_url(&self, url: &str) -> Result<String, Failed> {
        self.gate()?;
        seq_accounts::oauth::CurlExchange.get_url(url)
    }
    fn post_form(&self, url: &str, form: &str) -> Result<String, Failed> {
        self.gate()?;
        seq_accounts::oauth::CurlExchange.post_form(url, form)
    }
    fn post_json(&self, url: &str, body: &str) -> Result<String, Failed> {
        self.gate()?;
        seq_accounts::oauth::CurlExchange.post_json(url, body)
    }
}

/// Gives Nova's own gh runs for github.com this sign-in's token (`worktree::set_app_token_source`); the app calls it
/// once at launch. Each gh run reads the OS credential store, so a sign-in or a sign-out applies to the next run.
pub fn install() {
    sequence_core::worktree::set_app_token_source(Some(std::sync::Arc::new(|| {
        token(
            &*seq_vault::default_store(),
            &Site::here(),
            &client_id(),
            now_ms(),
        )
    })));
}

/// The app's calls with this process's credential store and the system curl (the page runs each off the UI thread).
pub mod here {
    use super::*;
    pub fn signed_in() -> bool {
        super::signed_in(&*seq_vault::default_store())
    }
    pub fn start() -> Result<Prompt, String> {
        super::start(&Site::here(), &client_id(), now_ms())
    }
    pub fn wait(prompt: &Prompt, cancel: &AtomicBool) -> Result<(), String> {
        super::wait(
            &Site::here(),
            &*seq_vault::default_store(),
            &client_id(),
            prompt,
            cancel,
            &|s| std::thread::sleep(std::time::Duration::from_secs(s)),
            &now_ms,
        )
    }
    pub fn sign_out() -> Result<(), String> {
        super::sign_out(&*seq_vault::default_store()).map_err(|e| e.to_string())
    }

    /// The app's one open connector sign-in ([`Open`]).
    static OPEN: Open = Open::new();
    pub fn closes() -> Closes<'static> {
        Closes(&OPEN)
    }
    pub fn open_start() -> Result<Option<Prompt>, String> {
        OPEN.start(
            &*seq_vault::default_store(),
            &Site::here(),
            &client_id(),
            now_ms(),
        )
    }
    pub fn open_wait() -> Result<(), String> {
        OPEN.wait(
            &*seq_vault::default_store(),
            &Site::here(),
            &client_id(),
            &|s, stop| OPEN.nap(s, stop),
            &now_ms,
        )
    }
    pub fn open_cancel() -> bool {
        OPEN.cancel()
    }
}

/// The kept session, if there is a readable one.
pub fn load(store: &dyn Store) -> Option<Session> {
    let text = seq_vault::connector_load_from(store, VAULT_ID, VAULT_KEY).ok()??;
    serde_json::from_str(&text).ok()
}

/// Sessions kept by this process so far: a background reader that found none waits for this to move.
static KEPT: AtomicU64 = AtomicU64::new(0);

/// How many sessions this process has kept (a sign-in, a renewal): [`load`] is worth asking again once it moves.
pub fn kept() -> u64 {
    KEPT.load(Ordering::SeqCst)
}

fn save(store: &dyn Store, s: &Session) -> Result<(), VaultError> {
    let text = serde_json::to_string(s).map_err(|e| VaultError::Failed(e.to_string()))?;
    seq_vault::connector_store_in(store, VAULT_ID, VAULT_KEY, &text)?;
    KEPT.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

/// A debug run's sign-in to a fake GitHub (a scripted run's `github` step): `access` kept as the session, with no
/// expiry. Refused where the sign-in may reach github.com, so it never writes the person's own store.
pub fn keep_debug(store: &dyn Store, site: &Site, access: &str) -> Result<(), String> {
    if site.reaches_github() {
        return Err("Only a test profile keeps a made-up GitHub sign-in.".into());
    }
    if access.is_empty()
        || !access
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err("A GitHub token is letters, digits and _.".into());
    }
    let s = Session {
        access: access.into(),
        access_expires_ms: None,
        refresh: None,
        refresh_expires_ms: None,
    };
    save(store, &s).map_err(|e| e.to_string())
}

/// Whether a session is kept.
pub fn signed_in(store: &dyn Store) -> bool {
    load(store).is_some()
}

/// Sign out: deletes the kept session.
pub fn sign_out(store: &dyn Store) -> Result<(), VaultError> {
    seq_vault::connector_delete_in(store, VAULT_ID, VAULT_KEY)
}

/// A live token for github.com, or `None` when signed out or it cannot be renewed (T3's `token` and `refresh`): a token
/// about to expire is renewed with the refresh token and the client id; GitHub refusing the refresh signs out.
pub fn token(store: &dyn Store, fetch: &dyn Fetch, client_id: &str, now: u64) -> Option<String> {
    renewed(store, load(store)?, fetch, client_id, now)
}

/// [`token`] for the session `s` already read from `store`.
pub fn renewed(
    store: &dyn Store,
    s: Session,
    fetch: &dyn Fetch,
    client_id: &str,
    now: u64,
) -> Option<String> {
    if s.access_expires_ms.is_none_or(|t| t > now + RENEW_EARLY_MS) {
        return Some(s.access);
    }
    let refresh = match (&s.refresh, s.refresh_expires_ms) {
        (Some(r), exp) if exp.is_none_or(|t| t > now) => r.clone(),
        _ => {
            let _ = sign_out(store);
            return None;
        }
    };
    let r: TokenResponse = post(
        fetch,
        "/login/oauth/access_token",
        &[
            ("client_id", client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh),
        ],
    )
    .ok()?;
    if matches!(
        r.error.as_deref(),
        Some("bad_refresh_token" | "incorrect_client_credentials")
    ) {
        let _ = sign_out(store);
        return None;
    }
    let access = r.access_token.clone()?;
    let next = session_from(now, &r, access.clone());
    // GitHub has retired the old pair, so the new token is the only good one even if it could not be kept.
    let _ = save(store, &next);
    Some(access)
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_vault::MemStore;
    use sequence_core::sync::Mutex;

    /// A debug run (a test profile, or debug variables that name no usable one) never reaches github.com: every call
    /// is refused with a clear error before curl runs, so in a test world only a fake GitHub answers. A normal run's
    /// site lets calls through (control: nothing is sent here).
    #[test]
    fn a_test_world_never_reaches_github() {
        use seq_vault::Backend;
        let profile = Site::on(&Backend::Profile(std::env::temp_dir()));
        assert!(profile.gate().is_err(), "a test profile is refused");
        assert!(Site::on(&Backend::Refused("no profile".into()))
            .gate()
            .is_err());
        assert!(
            Site::on(&Backend::Os).gate().is_ok(),
            "control: a normal run goes through"
        );
        let e = start(&profile, CLIENT_ID, 0).unwrap_err();
        assert!(e.contains("A test profile never reaches GitHub."), "{e}");
        // A kept session due for renewal, with its refresh token: the renewal is the call that reaches GitHub.
        let due = || Session {
            access: "ghu_test_old".into(),
            access_expires_ms: Some(1_000),
            refresh: Some("ghr_test_r".into()),
            refresh_expires_ms: None,
        };
        let control = MemStore::default();
        save(&control, &due()).unwrap();
        let gh = Fake::new(&[r#"{"access_token":"ghu_test_new","expires_in":28800}"#]);
        assert_eq!(
            token(&control, &gh, CLIENT_ID, 10_000).as_deref(),
            Some("ghu_test_new"),
            "control: this session goes to GitHub to renew"
        );
        assert_eq!(gh.sent().len(), 1);
        let store = MemStore::default();
        save(&store, &due()).unwrap();
        assert_eq!(token(&store, &profile, CLIENT_ID, 10_000), None, "refused");
        assert!(signed_in(&store), "and kept: GitHub did not refuse it");
    }

    /// Every GitHub App sign-in and renewal outside this file passes a [`Site`] (or a test's fake), never the bare
    /// curl: a call that passed `CurlExchange` would reach github.com from a test profile. The scan finds a planted one.
    #[test]
    fn every_github_sign_in_and_renewal_goes_through_the_site() {
        let planted = "let gh = crate::github_app::token(\n    vault,\n    &oauth::CurlExchange,\n    &id,\n);";
        assert_eq!(bare_calls("planted.rs", planted).len(), 1, "control: found");
        let site = "crate::github_app::token(vault, &crate::github_app::Site::here(), &id, now)";
        assert!(
            bare_calls("site.rs", site).is_empty(),
            "control: a Site passes"
        );
        let (mut found, mut files) = (Vec::new(), 0);
        let mut dirs = vec![std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src"
        ))];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("github_app.rs")
                {
                    files += 1;
                    let src = std::fs::read_to_string(&p).unwrap();
                    found.extend(bare_calls(&p.display().to_string(), &src));
                }
            }
        }
        assert!(files > 20, "the scan read the crate ({files} files)");
        assert!(
            found.is_empty(),
            "GitHub calls through the bare curl: {found:?}"
        );
    }

    /// The GitHub App calls (`token`, `start`, `wait`) in `src` whose arguments name `CurlExchange`, as `file:offset`.
    fn bare_calls(file: &str, src: &str) -> Vec<String> {
        let mut out = Vec::new();
        for call in ["app::token(", "app::start(", "app::wait("] {
            for (at, _) in src.match_indices(call) {
                let args = &src[at + call.len()..];
                let mut depth = 1;
                let end = (args.char_indices())
                    .find(|&(_, c)| {
                        depth += match c {
                            '(' => 1,
                            ')' => -1,
                            _ => 0,
                        };
                        depth == 0
                    })
                    .map_or(args.len(), |(i, _)| i);
                if args[..end].contains("CurlExchange") {
                    out.push(format!("{file}:{at}"));
                }
            }
        }
        out
    }

    /// A GitHub that answers each POST from a queue and records the forms it was sent.
    struct Fake {
        answers: Mutex<Vec<&'static str>>,
        sent: Mutex<Vec<(String, String)>>,
    }
    impl Fake {
        fn new(answers: &[&'static str]) -> Self {
            Fake {
                answers: Mutex::new(answers.iter().rev().copied().collect()),
                sent: Mutex::default(),
            }
        }
        fn sent(&self) -> Vec<(String, String)> {
            self.sent.lock().unwrap().clone()
        }
    }
    impl Fetch for Fake {
        fn get_url(&self, _: &str) -> Result<String, Failed> {
            Err(Failed::Other("no GET".into()))
        }
        fn post_form(&self, url: &str, form: &str) -> Result<String, Failed> {
            self.sent.lock().unwrap().push((url.into(), form.into()));
            self.answers
                .lock()
                .unwrap()
                .pop()
                .map(String::from)
                .ok_or(Failed::Other("no answer left".into()))
        }
        fn post_json(&self, _: &str, _: &str) -> Result<String, Failed> {
            Err(Failed::Other("no JSON".into()))
        }
    }

    const CODE: &str = r#"{"device_code":"dc1","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":900,"interval":5}"#;
    const TOKEN: &str = r#"{"access_token":"ghu_test_a","expires_in":28800,"refresh_token":"ghr_test_r","refresh_token_expires_in":15897600}"#;

    #[test]
    fn a_sign_in_waits_slows_down_then_keeps_the_session_in_the_store() {
        let gh = Fake::new(&[
            CODE,
            r#"{"error":"authorization_pending"}"#,
            r#"{"error":"slow_down","interval":10}"#,
            TOKEN,
        ]);
        let store = MemStore::default();
        let p = start(&gh, "cid", 1_000).unwrap();
        assert_eq!(
            (p.user_code.as_str(), p.expires_at_ms),
            ("ABCD-1234", 901_000)
        );
        let slept = Mutex::new(Vec::new());
        wait(
            &gh,
            &store,
            "cid",
            &p,
            &AtomicBool::new(false),
            &|s| slept.lock().unwrap().push(s),
            &|| 2_000,
        )
        .unwrap();
        assert_eq!(
            *slept.lock().unwrap(),
            [5, 5, 10],
            "slow_down raises the interval"
        );
        let sent = gh.sent();
        assert_eq!(
            sent[0],
            (
                "https://github.com/login/device/code".into(),
                "client_id=cid".into()
            )
        );
        assert_eq!(
            sent[1].1,
            "client_id=cid&device_code=dc1&grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"
        );
        assert!(signed_in(&store));
        assert_eq!(
            token(&store, &gh, "cid", 2_000).as_deref(),
            Some("ghu_test_a"),
            "a fresh token is used as is"
        );
        assert_eq!(gh.sent().len(), 4, "no refresh for a fresh token");
        let names = store.asked();
        assert!(
            names
                .iter()
                .all(|n| n.target == "Sequence connector/github-app/session"),
            "one store item: {names:?}"
        );
    }

    #[test]
    fn denied_expired_cancelled_and_bad_answers_keep_nothing() {
        let store = MemStore::default();
        let never = AtomicBool::new(false);
        let gh = Fake::new(&[CODE, r#"{"error":"access_denied"}"#]);
        let p = start(&gh, "cid", 0).unwrap();
        assert_eq!(
            wait(&gh, &store, "cid", &p, &never, &|_| {}, &|| 1).unwrap_err(),
            "The sign-in was cancelled on GitHub."
        );
        let gh = Fake::new(&[CODE]);
        let p = start(&gh, "cid", 0).unwrap();
        assert_eq!(
            wait(&gh, &store, "cid", &p, &never, &|_| {}, &|| 900_000).unwrap_err(),
            EXPIRED,
            "past its expiry"
        );
        let gh = Fake::new(&[CODE, TOKEN]);
        let p = start(&gh, "cid", 0).unwrap();
        assert_eq!(
            wait(
                &gh,
                &store,
                "cid",
                &p,
                &AtomicBool::new(true),
                &|_| {},
                &|| 1
            )
            .unwrap_err(),
            CANCELLED
        );
        assert!(!signed_in(&store), "nothing kept");
        let gh = Fake::new(&[
            r#"{"device_code":"d","user_code":"u","verification_uri":"https://evil.example/login","expires_in":9}"#,
        ]);
        assert!(
            start(&gh, "cid", 0).is_err(),
            "a verification address off github.com is refused"
        );
        let gh = Fake::new(&[
            r#"{"error":"unauthorized_client","error_description":"Device flow is off."}"#,
        ]);
        assert_eq!(start(&gh, "cid", 0).unwrap_err(), "Device flow is off.");
    }

    #[test]
    fn an_expiring_token_is_renewed_and_a_refused_refresh_signs_out() {
        let store = MemStore::default();
        let gh = Fake::new(&[CODE, TOKEN]);
        let p = start(&gh, "cid", 0).unwrap();
        wait(
            &gh,
            &store,
            "cid",
            &p,
            &AtomicBool::new(false),
            &|_| {},
            &|| 0,
        )
        .unwrap();
        let late = 28_800_000 - 30_000; // inside the renew window
        let gh = Fake::new(&[
            r#"{"access_token":"ghu_test_b","expires_in":28800,"refresh_token":"ghr_test_r2"}"#,
        ]);
        assert_eq!(
            token(&store, &gh, "cid", late).as_deref(),
            Some("ghu_test_b")
        );
        assert_eq!(
            gh.sent()[0].1,
            "client_id=cid&grant_type=refresh_token&refresh_token=ghr_test_r"
        );
        assert_eq!(
            token(&store, &Fake::new(&[]), "cid", late).as_deref(),
            Some("ghu_test_b"),
            "the renewed one was kept"
        );
        let later = late + 28_800_000;
        let gh = Fake::new(&[r#"{"error":"bad_refresh_token"}"#]);
        assert_eq!(token(&store, &gh, "cid", later), None);
        assert!(!signed_in(&store), "GitHub refused the refresh: signed out");
    }

    #[test]
    fn sign_out_deletes_and_debug_never_prints_a_token() {
        let store = MemStore::default();
        let gh = Fake::new(&[CODE, TOKEN]);
        let p = start(&gh, "cid", 0).unwrap();
        wait(
            &gh,
            &store,
            "cid",
            &p,
            &AtomicBool::new(false),
            &|_| {},
            &|| 0,
        )
        .unwrap();
        let shown = format!("{:?} {:?}", load(&store).unwrap(), p);
        assert!(
            !shown.contains("ghu_test_a")
                && !shown.contains("ghr_test_r")
                && !shown.contains("dc1"),
            "{shown}"
        );
        sign_out(&store).unwrap();
        assert!(!signed_in(&store) && token(&store, &gh, "cid", 0).is_none());
    }

    /// A scripted debug run signs in to a fake GitHub (`SEQUENCE_GITHUB_API`) with a made-up token: kept as the session
    /// and read back as the token, with no renewal. A run whose sign-in may reach github.com (the OS store) is refused
    /// and keeps nothing, so a script can never write the person's own sign-in.
    #[test]
    fn a_debug_run_keeps_a_fake_sign_in_and_a_normal_run_refuses_it() {
        use seq_vault::Backend;
        let store = MemStore::default();
        let e = keep_debug(&store, &Site::on(&Backend::Os), "fake_ana").unwrap_err();
        assert!(e.contains("test profile"), "{e}");
        assert!(!signed_in(&store), "a normal run keeps nothing");
        let debug = Site::on(&Backend::Profile(std::env::temp_dir()));
        assert!(
            keep_debug(&store, &debug, "fake ana").is_err(),
            "a token a GitHub call cannot carry"
        );
        keep_debug(&store, &debug, "fake_ana").unwrap();
        let gh = Fake::new(&[]);
        assert_eq!(
            token(&store, &gh, CLIENT_ID, now_ms()).as_deref(),
            Some("fake_ana")
        );
        assert!(gh.sent().is_empty(), "never renewed");
    }

    /// Connectors > GitHub: signed in already, Connect needs no code and GitHub is not asked; signed out, one
    /// code is open, and its wait keeps the session and closes it.
    #[test]
    fn the_connector_sign_in_opens_a_code_only_when_signed_out() {
        let (open, store) = (Open::default(), MemStore::default());
        let idle = |open: &Open| open.wait(&store, &Fake::new(&[]), "cid", &|_, _| {}, &|| 1);
        assert_eq!(idle(&open).unwrap_err(), NOT_OPEN);
        assert!(!open.cancel(), "nothing open to cancel");
        let gh = Fake::new(&[CODE, TOKEN]);
        let p = open.start(&store, &gh, "cid", 0).unwrap().expect("a code");
        assert_eq!(p.user_code, "ABCD-1234");
        open.wait(&store, &gh, "cid", &|_, _| {}, &|| 1).unwrap();
        assert!(signed_in(&store), "kept");
        assert_eq!(idle(&open).unwrap_err(), NOT_OPEN, "the wait closed it");
        let none = Fake::new(&[]);
        assert_eq!(open.start(&store, &none, "cid", 0).unwrap(), None);
        assert!(none.sent().is_empty(), "signed in: GitHub was not asked");
    }

    /// Cancel closes the open code; a wait already polling ends at its next tick when Cancel or a newer code lands,
    /// keeps nothing, and leaves the newer code open.
    #[test]
    fn cancel_and_a_newer_code_end_the_open_wait_with_nothing_kept() {
        let (open, store) = (Open::default(), MemStore::default());
        open.start(&store, &Fake::new(&[CODE]), "cid", 0).unwrap();
        assert!(open.cancel());
        let left = open.wait(&store, &Fake::new(&[]), "cid", &|_, _| {}, &|| 1);
        assert_eq!(left.unwrap_err(), NOT_OPEN, "Cancel closed it");

        let open = std::sync::Arc::new(Open::default());
        open.start(&store, &Fake::new(&[CODE]), "cid", 0).unwrap();
        let (asleep, sleeping) = std::sync::mpsc::channel();
        let (wake, woken) = std::sync::mpsc::channel::<()>();
        let o = open.clone();
        let waiting = std::thread::spawn(move || {
            let (store, gh) = (MemStore::default(), Fake::new(&[TOKEN]));
            let tick = |_: u64, _: &AtomicBool| {
                asleep.send(()).unwrap();
                woken.recv().unwrap();
            };
            let r = o.wait(&store, &gh, "cid", &tick, &|| 1);
            (r, signed_in(&store), gh.sent().len())
        });
        sleeping.recv().unwrap();
        open.start(&store, &Fake::new(&[CODE]), "cid", 0).unwrap();
        wake.send(()).unwrap();
        let (r, kept, asked) = waiting.join().unwrap();
        assert_eq!(r.unwrap_err(), CANCELLED);
        assert!(!kept && asked == 0, "the replaced code kept nothing");
        assert!(open.cancel(), "the newer code is still open");
    }

    /// Signed in elsewhere while a code was open (Settings, another window): Connect finds the session, and the stale
    /// code closes with it rather than lingering for a later wait.
    #[test]
    fn a_sign_in_found_at_start_closes_a_stale_code() {
        let (open, store) = (Open::default(), MemStore::default());
        open.start(&store, &Fake::new(&[CODE]), "cid", 0).unwrap();
        let gh = Fake::new(&[CODE, TOKEN]);
        let p = start(&gh, "cid", 0).unwrap();
        wait(
            &gh,
            &store,
            "cid",
            &p,
            &AtomicBool::new(false),
            &|_| {},
            &|| 1,
        )
        .unwrap();
        assert_eq!(open.start(&store, &Fake::new(&[]), "cid", 0).unwrap(), None);
        assert!(!open.cancel(), "the stale code was closed");
    }

    /// A code lives an hour at most, whatever lifetime the answer claims, and a huge one never overflows the clock.
    #[test]
    fn a_code_lives_an_hour_at_most() {
        let huge = r#"{"device_code":"d","user_code":"u","verification_uri":"https://github.com/login/device","expires_in":18446744073709551615}"#;
        let p = start(&Fake::new(&[huge]), "cid", 1_000).unwrap();
        assert_eq!(p.expires_at_ms, 1_000 + 3_600_000);
        let p = start(&Fake::new(&[CODE]), "cid", 1_000).unwrap();
        assert_eq!(
            p.expires_at_ms, 901_000,
            "control: a normal lifetime stands"
        );
    }

    /// Cancel wakes the wait between polls at once, not at the end of GitHub's interval.
    #[test]
    fn cancel_wakes_the_wait_between_polls_at_once() {
        let open = std::sync::Arc::new(Open::default());
        open.start(&MemStore::default(), &Fake::new(&[CODE]), "cid", 0)
            .unwrap();
        let stop = open.slot().clone().expect("open").1;
        let (done, finished) = std::sync::mpsc::channel();
        let o = open.clone();
        std::thread::spawn(move || {
            o.nap(30, &stop);
            done.send(()).unwrap();
        });
        assert!(open.cancel());
        assert!(
            finished
                .recv_timeout(std::time::Duration::from_secs(5))
                .is_ok(),
            "Cancel ended a 30 second wait"
        );
    }

    /// The bridge's guard closes the open code when the window goes, so its wait ends and keeps nothing.
    #[test]
    fn the_window_going_closes_its_open_code() {
        let open = Open::default();
        open.start(&MemStore::default(), &Fake::new(&[CODE]), "cid", 0)
            .unwrap();
        drop(Closes(&open));
        assert!(!open.cancel(), "dropping the guard closed it");
    }

    #[test]
    fn the_client_id_defaults_to_the_nova_app() {
        assert_eq!(CLIENT_ID, "Iv23liPb7yX6H2UXOM8P");
        if std::env::var_os(CLIENT_ID_VAR).is_none() {
            assert_eq!(client_id(), CLIENT_ID);
        }
    }
}
