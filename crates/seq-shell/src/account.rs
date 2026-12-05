//! Settings > Account: sign in to a `seq-idd` registry by emailed code, then this computer joins the account
//! by attesting its machine key — the same key peer chats use (`peers`, one key per computer, never a file).
//! The session token lives in the OS credential store under `account-session`; the registry's URL is
//! `SEQUENCE_ID_URL` or the `account.id_url` app setting (the environment wins), checked by the connectors'
//! https-except-loopback rule. An account is a convenience on top of the device-to-device model: with no URL
//! and no session every answer is simply "not signed in".
use crate::peers::commands::{now_ms, Peers};
use crate::{e, Api, Events, R};
use seq_id::{attestation_message_v2, AttestPurpose, Attestation};
pub use seq_id::{Machine, MachineState, Person};
pub use seq_peer::id::Identity;
use seq_peer::id::{self, KeyId, KeyVault, MACHINE_KEY_LABEL};
use sequence_core::Store;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// The `app_kv` key for the registry's URL (`SEQUENCE_ID_URL` wins over it).
pub const URL_KEY: &str = "account.id_url";
/// The OS credential-store label of the session token: 32 secret bytes, never a file.
const SESSION_LABEL: &str = "account-session";

/// How the app talks to seq-idd: JSON over the system `curl` (TLS stays out of our binary, the same choice
/// the OAuth verbs make). Tests answer through a fake or a real `serve` socket.
pub trait IdHttp {
    fn call(
        &self,
        method: &str,
        url: &str,
        token: Option<&str>,
        body: Option<&serde_json::Value>,
    ) -> Result<(u16, String), String>;
}

/// Real calls, built like `seq_accounts::oauth::CurlExchange`: status appended by `-w`, a 64 KiB cap, and
/// never `-f`, so a refusal's `{"error"}` body reaches the caller.
pub struct CurlId;

impl IdHttp for CurlId {
    fn call(
        &self,
        method: &str,
        url: &str,
        token: Option<&str>,
        body: Option<&serde_json::Value>,
    ) -> Result<(u16, String), String> {
        let data = body.map(|b| b.to_string());
        let mut c = Command::new("curl");
        c.args([
            "-sS",
            "--max-time",
            "15",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "-H",
            "Accept: application/json",
        ]);
        if let Some(t) = token {
            c.args(["-H", &format!("Authorization: Bearer {t}")]);
        }
        if data.is_some() {
            c.args([
                "-H",
                "Content-Type: application/json",
                "--data-binary",
                "@-",
            ]);
        }
        c.arg("--url")
            .arg(url)
            .stdin(if data.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        sequence_core::process::hide_console(&mut c);
        let mut child = c
            .spawn()
            .map_err(|e| format!("could not start curl: {e}"))?;
        if let (Some(mut i), Some(d)) = (child.stdin.take(), data.as_ref()) {
            let _ = i.write_all(d.as_bytes());
        }
        let mut out = Vec::new();
        if let Some(o) = child.stdout.take() {
            let _ = o.take(64 * 1024 + 8).read_to_end(&mut out);
        }
        let _ = child.wait();
        let cut = out.iter().rposition(|&b| b == b'\n').unwrap_or(0);
        let code: u16 = String::from_utf8_lossy(&out[cut + 1..])
            .trim()
            .parse()
            .unwrap_or(0);
        out.truncate(cut);
        if code == 0 {
            return Err("the account server did not answer".into());
        }
        Ok((code, String::from_utf8_lossy(&out).into_owned()))
    }
}

/// What a call to the registry ends as: its JSON, a dead session, or a refusal worth showing.
enum Reply {
    Ok(serde_json::Value),
    Unauthorized,
    Failed(String),
}

fn call(
    http: &dyn IdHttp,
    method: &str,
    url: &str,
    token: Option<&str>,
    body: Option<&serde_json::Value>,
) -> Reply {
    match http.call(method, url, token, body) {
        Ok((200 | 204, s)) => Reply::Ok(crate::json_from_str(&s).unwrap_or_default()),
        Ok((401, _)) => Reply::Unauthorized,
        Ok((code, s)) => Reply::Failed(
            crate::json_from_str::<serde_json::Value>(&s)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("the account server answered {code}")),
        ),
        Err(why) => Reply::Failed(why),
    }
}

/// The device side of a fleet row, when peers run: is that machine in this computer's device circle (or
/// linked to it), is it online, and how far memory sync stands with it. The account row says *what the
/// account knows*; this says *what the device side made of it*.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DeviceState {
    /// The machine key's hex (matches `machines[].key`).
    pub key: String,
    /// A circle member or a linked computer: sync and device asks are open for it.
    pub linked: bool,
    /// Reachable now.
    pub online: bool,
    /// While online: `direct`, or `relay` when only a relay reaches it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The memory sync with it: `syncing`, `synced` or `stuck`; none while it is not in a sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    /// When its memory sync last had nothing left in flight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<i64>,
}

/// The account section's one answer object: the URL in effect, the sign-in state, the person, this
/// computer's row and the fleet.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AccountStatus {
    pub url: Option<String>,
    pub signed_in: bool,
    /// The session is bound to an already-active machine: it may admit and revoke.
    pub bound: bool,
    pub person: Option<Person>,
    /// This computer's row in the fleet (none until it registers).
    pub machine: Option<Machine>,
    pub machines: Vec<Machine>,
    /// Each fleet row's device side on this computer, in the machines' order (`linked: false` while an
    /// approved machine has not taken its circle yet). Empty when peers are off.
    #[serde(default)]
    pub devices: Vec<DeviceState>,
}

fn unsigned(store: &Store) -> AccountStatus {
    AccountStatus {
        url: id_url(store),
        signed_in: false,
        bound: false,
        person: None,
        machine: None,
        machines: vec![],
        devices: vec![],
    }
}

/// The registry URL: `SEQUENCE_ID_URL` first, then the `account.id_url` setting.
pub fn id_url(store: &Store) -> Option<String> {
    std::env::var("SEQUENCE_ID_URL")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| store.kv(URL_KEY).ok().flatten().filter(|u| !u.is_empty()))
}

fn base(store: &Store) -> R<String> {
    let u =
        id_url(store).ok_or("Set the account server first (the setting, or SEQUENCE_ID_URL).")?;
    seq_http_bridge::url_allowed(&u)?;
    Ok(u.trim_end_matches('/').to_string())
}

/// Set (or, empty, clear) the registry URL; checked by the connectors' https-except-loopback rule.
pub fn set_url(store: &Store, url: &str) -> R<()> {
    let u = url.trim();
    if !u.is_empty() {
        seq_http_bridge::url_allowed(u)?;
    }
    store.set_kv(URL_KEY, u).map_err(e)
}

fn token(secrets: &dyn seq_vault::Store) -> Result<Option<String>, String> {
    seq_vault::load_from(secrets, SESSION_LABEL)
        .map(|b| b.map(|s| id::hex(&s)))
        .map_err(e)
}

/// Whether this machine holds an account session token: a cheap check that never mints or writes anything.
pub fn has_session(secrets: &dyn seq_vault::Store) -> bool {
    token(secrets).ok().flatten().is_some()
}

/// `has_session` against this machine's own credential store.
pub fn signed_in() -> bool {
    has_session(&*seq_vault::default_store())
}

fn save_token(secrets: &dyn seq_vault::Store, t: &str) -> R<()> {
    let b: [u8; 32] = id::unhex(t)
        .and_then(|v| v.try_into().ok())
        .ok_or("the session token is not a token")?;
    seq_vault::store_in(secrets, SESSION_LABEL, &b).map_err(e)
}

fn drop_token(secrets: &dyn seq_vault::Store) {
    if let Ok(n) = seq_vault::name(SESSION_LABEL) {
        let _ = secrets.delete(&n);
    }
}

/// This machine's key only if it already exists: a status read never mints one.
fn stored_identity(keys: &dyn KeyVault) -> Option<Identity> {
    keys.load(MACHINE_KEY_LABEL)
        .ok()
        .flatten()
        .map(|s| Identity::from_seed(&s))
}

fn nonce(
    http: &dyn IdHttp,
    b: &str,
    token: Option<&str>,
    email: Option<&str>,
    purpose: AttestPurpose,
) -> R<String> {
    let mut body = serde_json::json!({"purpose": purpose.as_str()});
    if let Some(email) = email {
        body["email"] = email.into();
    }
    match call(http, "POST", &format!("{b}/v1/nonce"), token, Some(&body)) {
        Reply::Ok(v) => v["nonce"]
            .as_str()
            .map(str::to_string)
            .ok_or("the account server gave no nonce".into()),
        Reply::Unauthorized => Err("sign in first".into()),
        Reply::Failed(why) => Err(why),
    }
}

fn att(person_id: &str, me: &Identity, nonce: &str, purpose: AttestPurpose) -> Attestation {
    let (key, name, at) = (
        me.key(),
        crate::peers::devices::default_device_name(),
        seq_id::now(),
    );
    Attestation {
        key: key.to_hex(),
        name: name.clone(),
        at,
        sig: id::hex(&me.sign(&attestation_message_v2(
            person_id, &key, &name, at, nonce, purpose,
        ))),
        nonce: Some(nonce.into()),
        purpose: Some(purpose),
    }
}

fn changed(events: &dyn Events, s: &AccountStatus) {
    events.emit(
        "account://changed",
        serde_json::to_value(s).unwrap_or_default(),
    );
}

/// The account as it stands: the URL, the session and the fleet, binding a freshly-active session on the
/// way (an approved computer may admit the next without signing in again). With `peers` running, an active
/// machine carrying a circle takes it here (links the computer that admitted it and joins their chat), and
/// a revoked one drops its own links — the registry's word made real on the device side.
pub fn status(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    peers: Option<&Peers>,
) -> R<AccountStatus> {
    let Some(b) = id_url(store)
        .filter(|u| seq_http_bridge::url_allowed(u).is_ok())
        .map(|u| u.trim_end_matches('/').to_string())
    else {
        return Ok(unsigned(store));
    };
    let Some(t) = token(secrets)? else {
        return Ok(unsigned(store));
    };
    let v = match call(http, "GET", &format!("{b}/v1/session"), Some(&t), None) {
        Reply::Ok(v) => v,
        Reply::Unauthorized => {
            drop_token(secrets);
            return Ok(unsigned(store));
        }
        Reply::Failed(why) => return Err(why),
    };
    let person: Person = serde_json::from_value(v["person"].clone()).map_err(e)?;
    let machines: Vec<Machine> =
        match call(http, "GET", &format!("{b}/v1/machines"), Some(&t), None) {
            Reply::Ok(v) => serde_json::from_value(v["machines"].clone()).map_err(e)?,
            Reply::Unauthorized => {
                drop_token(secrets);
                return Ok(unsigned(store));
            }
            Reply::Failed(why) => return Err(why),
        };
    let me = stored_identity(keys);
    let mine = me
        .as_ref()
        .and_then(|id| machines.iter().find(|m| m.key == id.key()).cloned());
    let mut bound = !v["machine"].is_null();
    if !bound && matches!(&mine, Some(m) if m.state == MachineState::Active) {
        if let Some(me) = &me {
            if let Ok(n) = nonce(http, &b, Some(&t), None, AttestPurpose::Bind) {
                let a = att(&person.id, me, &n, AttestPurpose::Bind);
                bound = matches!(
                    call(
                        http,
                        "POST",
                        &format!("{b}/v1/session/bind"),
                        Some(&t),
                        Some(&serde_json::json!({"attestation": a})),
                    ),
                    Reply::Ok(_)
                );
            }
        }
    }
    let mut devices = vec![];
    if let Some(p) = peers.filter(|p| p.running()) {
        let now = now_ms();
        if let Some(m) = &mine {
            match m.state {
                MachineState::Active => {
                    if let Some(circle) = &m.circle {
                        // The account's word, applied to the device circle; a bad blob does not break status.
                        let _ = p.with(|machine| machine.account_take_circle(circle, now));
                    }
                }
                MachineState::Revoked => {
                    let _ = p.with(|machine| machine.account_dropped());
                }
                MachineState::Pending => {}
            }
        }
        devices = p
            .with_quiet(|machine| {
                let list = machine.device_list();
                Ok(machines
                    .iter()
                    .map(|row| {
                        let hex = row.key.to_hex();
                        let r = (list.devices.iter()).find(|d| !d.this && d.key == hex);
                        DeviceState {
                            key: hex,
                            linked: r.is_some(),
                            online: r.is_some_and(|d| d.online),
                            path: r.and_then(|d| d.path.clone()),
                            memory: r.and_then(|d| d.memory.clone()),
                            synced_at: r.and_then(|d| d.synced_at),
                        }
                    })
                    .collect())
            })
            .unwrap_or_default();
    }
    Ok(AccountStatus {
        url: Some(b),
        signed_in: true,
        bound,
        person: Some(person),
        machine: mine,
        machines,
        devices,
    })
}

/// Settings "Send sign-in code": emails `email` a six-digit code through the registry.
pub fn signin_start(store: &Store, http: &dyn IdHttp, email: &str) -> R<()> {
    match call(
        http,
        "POST",
        &format!("{}/v1/signin/code", base(store)?),
        None,
        Some(&serde_json::json!({"email": email})),
    ) {
        Reply::Ok(_) => Ok(()),
        Reply::Unauthorized => Err("sign in first".into()),
        Reply::Failed(why) => Err(why),
    }
}

/// Finishes a code sign-in and joins this computer: attestation, register, first-machine admit, bind. Each
/// step may lawfully refuse (already registered, still pending, not yet active); the status answers the
/// truth. The session is kept in the credential store before it is asked for.
#[allow(clippy::too_many_arguments)]
pub fn signin_finish(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    peers: Option<&Peers>,
    email: &str,
    code: &str,
) -> R<AccountStatus> {
    let b = base(store)?;
    let v = match call(
        http,
        "POST",
        &format!("{b}/v1/signin"),
        None,
        Some(&serde_json::json!({"email": email, "code": code})),
    ) {
        Reply::Ok(v) => v,
        Reply::Unauthorized => return Err("that code is done; ask for a new one".into()),
        Reply::Failed(why) => return Err(why),
    };
    let person: Person = serde_json::from_value(v["person"].clone()).map_err(e)?;
    let t = v["session"]
        .as_str()
        .ok_or("the sign-in gave no session")?
        .to_string();
    let me = seq_peer::id::machine_identity(keys).map_err(e)?;
    if let Ok(n) = nonce(http, &b, Some(&t), None, AttestPurpose::Register) {
        let a = att(&person.id, &me, &n, AttestPurpose::Register);
        let _ = call(
            http,
            "POST",
            &format!("{b}/v1/machines"),
            Some(&t),
            Some(&serde_json::json!({"attestation": a})),
        );
    }
    let _ = call(
        http,
        "POST",
        &format!("{b}/v1/machines/admit"),
        Some(&t),
        Some(&serde_json::json!({"key": me.key().to_hex()})),
    );
    if let Ok(n) = nonce(http, &b, Some(&t), None, AttestPurpose::Bind) {
        let a = att(&person.id, &me, &n, AttestPurpose::Bind);
        let _ = call(
            http,
            "POST",
            &format!("{b}/v1/session/bind"),
            Some(&t),
            Some(&serde_json::json!({"attestation": a})),
        );
    }
    save_token(secrets, &t)?;
    let s = status(store, secrets, keys, http, peers)?;
    changed(events, &s);
    Ok(s)
}

/// "Admit" on a trusted computer: a pending machine becomes active, and this computer links it into the
/// device circle — the signed circle goes with the admit for the new machine to take. With peers off the
/// admit still stands (the device side simply has nothing to link into yet).
pub fn admit(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    peers: Option<&Peers>,
    key: &str,
) -> R<AccountStatus> {
    let (b, t) = bound(store, secrets)?;
    let circle = match peers.filter(|p| p.running()) {
        Some(p) => {
            let k = KeyId::from_hex(key).ok_or("that computer's key is not a key")?;
            let name = match call(http, "GET", &format!("{b}/v1/machines"), Some(&t), None) {
                Reply::Ok(v) => serde_json::from_value::<Vec<Machine>>(v["machines"].clone())
                    .map_err(e)?
                    .into_iter()
                    .find(|m| m.key == k)
                    .map(|m| m.name),
                Reply::Unauthorized => return Err("sign in again".into()),
                Reply::Failed(why) => return Err(why),
            }
            .ok_or("that computer has not registered")?;
            let entries = p.with(|m| m.account_admit_computer(k, &name, now_ms()))?;
            Some(crate::json_to_string(&entries).map_err(e)?)
        }
        None => None,
    };
    match call(
        http,
        "POST",
        &format!("{b}/v1/machines/admit"),
        Some(&t),
        Some(&serde_json::json!({"key": key, "circle": circle})),
    ) {
        Reply::Failed(why) => return Err(why),
        Reply::Unauthorized => return Err("sign in again".into()),
        _ => {}
    }
    let s = status(store, secrets, keys, http, peers)?;
    changed(events, &s);
    Ok(s)
}

/// "Remove" on a trusted computer (a lost laptop): the machine is un-registered, and this computer ends
/// its link — the removal enters the device circle and reaches every member.
pub fn revoke(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    peers: Option<&Peers>,
    key: &str,
) -> R<AccountStatus> {
    let (b, t) = bound(store, secrets)?;
    match call(
        http,
        "POST",
        &format!("{b}/v1/machines/revoke"),
        Some(&t),
        Some(&serde_json::json!({"key": key})),
    ) {
        Reply::Failed(why) => return Err(why),
        Reply::Unauthorized => return Err("sign in again".into()),
        _ => {}
    }
    if let Some(p) = peers.filter(|p| p.running()) {
        p.with(|m| m.unlink(key, now_ms()).map(|_| ()))?;
    }
    let s = status(store, secrets, keys, http, peers)?;
    changed(events, &s);
    Ok(s)
}

/// Sign out everywhere: every session of the account dies server-side (its computers stay trusted); the local token is
/// dropped either way, so a lost server still signs this computer out.
pub fn signout(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    http: &dyn IdHttp,
    events: &dyn Events,
) -> R<()> {
    let mut why = None;
    if let (Ok(b), Ok(Some(t))) = (base(store), token(secrets)) {
        if let Reply::Failed(w) = call(http, "POST", &format!("{b}/v1/signout"), Some(&t), None) {
            why = Some(w);
        }
    }
    drop_token(secrets);
    changed(events, &unsigned(store));
    match why {
        Some(w) => Err(format!(
            "signed out on this computer; the server was not told: {w}"
        )),
        None => Ok(()),
    }
}

fn bound(store: &Store, secrets: &dyn seq_vault::Store) -> R<(String, String)> {
    Ok((base(store)?, token(secrets)?.ok_or("sign in first")?))
}

impl Api {
    /// This machine's peer state when the app runs it: the account's device-circle work goes through it.
    fn account_peers(&self) -> Option<Peers> {
        self.live.get().and_then(|l| l.peers.get().cloned())
    }

    /// The registry URL in effect and where it came from (`env`, `setting`, or `none`).
    pub fn account_url(&self) -> R<serde_json::Value> {
        let s = self.store.lock().unwrap();
        let env = std::env::var("SEQUENCE_ID_URL")
            .ok()
            .filter(|u| !u.is_empty());
        let (url, from) = match (env, s.kv(URL_KEY).ok().flatten().filter(|u| !u.is_empty())) {
            (Some(u), _) => (Some(u), "env"),
            (None, Some(u)) => (Some(u), "setting"),
            (None, None) => (None, "none"),
        };
        Ok(serde_json::json!({"url": url, "from": from}))
    }

    /// Settings field for the registry URL ("" clears it).
    pub fn account_set_url(&self, url: &str) -> R<()> {
        set_url(&self.store.lock().unwrap(), url)
    }

    /// The account section's state.
    pub fn account_status(&self) -> R<AccountStatus> {
        status(
            &self.store.lock().unwrap(),
            &*seq_vault::default_store(),
            &crate::peers::vault::OsVault,
            &CurlId,
            self.account_peers().as_ref(),
        )
    }

    /// "Send sign-in code".
    pub fn account_signin_start(&self, email: &str) -> R<()> {
        signin_start(&self.store.lock().unwrap(), &CurlId, email)
    }

    /// "Sign in" with the emailed code; also registers this computer and admits it when it is the first.
    /// Run it off the UI thread (curl).
    pub fn account_signin_finish(&self, email: &str, code: &str) -> R<AccountStatus> {
        signin_finish(
            &self.store.lock().unwrap(),
            &*seq_vault::default_store(),
            &crate::peers::vault::OsVault,
            &CurlId,
            &*self.events,
            self.account_peers().as_ref(),
            email,
            code,
        )
    }

    /// "Admit" beside a pending computer, on one the account already trusts.
    pub fn account_admit(&self, key: &str) -> R<AccountStatus> {
        admit(
            &self.store.lock().unwrap(),
            &*seq_vault::default_store(),
            &crate::peers::vault::OsVault,
            &CurlId,
            &*self.events,
            self.account_peers().as_ref(),
            key,
        )
    }

    /// "Remove" beside an active computer (a lost laptop), on one the account already trusts.
    pub fn account_revoke(&self, key: &str) -> R<AccountStatus> {
        revoke(
            &self.store.lock().unwrap(),
            &*seq_vault::default_store(),
            &crate::peers::vault::OsVault,
            &CurlId,
            &*self.events,
            self.account_peers().as_ref(),
            key,
        )
    }

    /// "Sign out everywhere".
    pub fn account_signout(&self) -> R<()> {
        signout(
            &self.store.lock().unwrap(),
            &*seq_vault::default_store(),
            &CurlId,
            &*self.events,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NoEvents;
    use seq_id::Mailer;
    use sequence_core::sync::Mutex;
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

    /// A real `seq-idd` on loopback with an in-memory registry and a mailer that keeps codes.
    fn boot() -> (u16, SentMail) {
        let mail = SentMail::default();
        let app = seq_idd::App {
            reg: seq_id::Registry::new(seq_id::SqliteStore::memory().unwrap()),
            mailer: Box::new(mail.clone()),
            claims: None,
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
                seq_idd::serve(l, app).await.unwrap();
            });
        });
        (port, mail)
    }

    /// The account calls over real HTTP to the test server (`CurlId` shells out; tests never do).
    struct TcpId(u16);
    impl IdHttp for TcpId {
        fn call(
            &self,
            method: &str,
            url: &str,
            token: Option<&str>,
            body: Option<&serde_json::Value>,
        ) -> Result<(u16, String), String> {
            let path = &url[url.find("/v1").ok_or("not a registry URL")?..];
            let mut c = TcpStream::connect(("127.0.0.1", self.0)).map_err(|e| e.to_string())?;
            let auth = token
                .map(|t| format!("authorization: Bearer {t}\r\n"))
                .unwrap_or_default();
            let body = body.map(|b| b.to_string()).unwrap_or_default();
            write!(
                c,
                "{method} {path} HTTP/1.1\r\nhost: x\r\n{auth}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .map_err(|e| e.to_string())?;
            let mut res = String::new();
            c.read_to_string(&mut res).map_err(|e| e.to_string())?;
            let (head, body) = res.split_once("\r\n\r\n").unwrap_or((&res, ""));
            let code: u16 = head
                .split_whitespace()
                .nth(1)
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            Ok((code, body.to_string()))
        }
    }

    fn code(mail: &SentMail) -> String {
        mail.0.lock().unwrap().last().unwrap().1.clone()
    }

    /// A peers `Machine` on `kv` (so its machine key is the account's too), offline, consented — what the
    /// app hands `account_*` calls through `live.peers`.
    fn peer_machine(
        kv: &crate::peers::testing::MemVault,
        name: &str,
    ) -> crate::peers::commands::Peers {
        use crate::peers::machine::{Machine as PeerMachine, NetFactory};
        use crate::peers::net::{Net, OfflineNet};
        use crate::peers::store::PeerDb;
        let f: NetFactory = Box::new(|id, _| Ok(Box::new(OfflineNet(id.key())) as Box<dyn Net>));
        let mut m = PeerMachine::with_db(PeerDb::memory().unwrap(), kv, name, f, now_ms()).unwrap();
        m.acknowledge(now_ms()).unwrap();
        Arc::new(crate::peers::commands::PeersApp::on(m))
    }

    #[test]
    fn two_computers_sign_in_admit_bind_and_revoke() {
        let (port, mail) = boot();
        let http = TcpId(port);
        let store = Store::memory_db().unwrap();
        let ev = NoEvents;
        set_url(&store, &format!("http://127.0.0.1:{port}")).unwrap();

        // First computer: code sign-in joins and self-admits, bound at once.
        signin_start(&store, &http, "rae@example.com").unwrap();
        let (sec1, kv1) = (
            seq_vault::MemStore::default(),
            crate::peers::testing::MemVault::default(),
        );
        let peers1 = peer_machine(&kv1, "Air");
        let s = signin_finish(
            &store,
            &sec1,
            &kv1,
            &http,
            &ev,
            Some(&peers1),
            "rae@example.com",
            &code(&mail),
        )
        .unwrap();
        assert!(s.signed_in && s.bound);
        assert_eq!(s.machine.unwrap().state, MachineState::Active);
        assert_eq!(s.machines.len(), 1);

        // Second computer: joins pending — nothing admits it yet.
        let (sec2, kv2) = (
            seq_vault::MemStore::default(),
            crate::peers::testing::MemVault::default(),
        );
        let peers2 = peer_machine(&kv2, "Mini");
        signin_start(&store, &http, "rae@example.com").unwrap();
        let s2 = signin_finish(
            &store,
            &sec2,
            &kv2,
            &http,
            &ev,
            Some(&peers2),
            "rae@example.com",
            &code(&mail),
        )
        .unwrap();
        let key2 = s2.machine.unwrap().key.to_hex();
        let k2 = KeyId::from_hex(&key2).unwrap();
        assert_eq!(s2.machines[1].state, MachineState::Pending);
        assert!(!s2.bound);

        // The trusted computer admits it: the registry goes active and the circle the admit carries links
        // the new machine on this side too.
        let s1 = admit(&store, &sec1, &kv1, &http, &ev, Some(&peers1), &key2).unwrap();
        assert!(s1.machines.iter().all(|m| m.state == MachineState::Active));
        let d2 = s1.devices.iter().find(|d| d.key == key2).unwrap();
        assert!(d2.linked && !d2.online, "admit linked the new machine here");
        let blob = s1.machines[1].circle.clone();
        assert!(
            blob.is_some(),
            "the admit leaves the circle for the new machine"
        );
        peers1
            .with(|m| {
                assert!(
                    (m.social.circle()).is_some_and(|c| c.is_member(&k2)),
                    "admit linked the new machine into this computer's circle"
                );
                Ok(())
            })
            .unwrap();

        // Its next status binds the session and takes the circle: the account's word made real.
        let s2b = status(&store, &sec2, &kv2, &http, Some(&peers2)).unwrap();
        assert!(s2b.bound, "an approved computer binds on its next status");
        let key1 = s.machines[0].key.to_hex();
        let d1 = s2b.devices.iter().find(|d| d.key == key1).unwrap();
        assert!(
            d1.linked,
            "the new computer's status shows its sponsor linked"
        );
        peers2
            .with(|m| {
                assert!(
                    (m.social.circle()).is_some_and(|c| c.is_member(&k2)),
                    "the new computer took the circle the account carried"
                );
                assert!(
                    (m.social.devices().iter()).any(|d| !d.host),
                    "and linked the computer that admitted it"
                );
                Ok(())
            })
            .unwrap();

        // Revoke from the first computer (a lost laptop): the link leaves the circle on this side, and the
        // revoked one's next status drops its own links with no circle frame sent.
        let s1 = revoke(&store, &sec1, &kv1, &http, &ev, Some(&peers1), &key2).unwrap();
        assert_eq!(s1.machines[1].state, MachineState::Revoked);
        peers1
            .with(|m| {
                assert!(
                    !(m.social.circle()).is_some_and(|c| c.is_member(&k2)),
                    "revoke removed the machine from this computer's circle"
                );
                Ok(())
            })
            .unwrap();
        // The revoked computer's sessions died with it server-side, so its status is simply signed out; its
        // own links end when the signed unlink the revoker queued reaches it, as on any removal.
        let s2c = status(&store, &sec2, &kv2, &http, Some(&peers2)).unwrap();
        assert!(!s2c.signed_in, "a revoked computer's session is gone");

        signout(&store, &sec1, &http, &ev).unwrap();
        assert!(
            !status(&store, &sec1, &kv1, &http, Some(&peers1))
                .unwrap()
                .signed_in
        );
        assert!(
            !status(&store, &sec2, &kv2, &http, Some(&peers2))
                .unwrap()
                .signed_in
        );
    }

    #[test]
    fn no_url_is_simply_not_signed_in() {
        let store = Store::memory_db().unwrap();
        let s = status(
            &store,
            &seq_vault::MemStore::default(),
            &crate::peers::testing::MemVault::default(),
            &TcpId(1),
            None,
        )
        .unwrap();
        assert!(!s.signed_in && s.url.is_none());
        assert!(signin_start(&store, &TcpId(1), "rae@example.com")
            .unwrap_err()
            .contains("Set the account server"));
        set_url(&store, "http://example.com").unwrap_err();
        set_url(&store, "https://id.example.com").unwrap();
        assert_eq!(id_url(&store).as_deref(), Some("https://id.example.com"));
    }

    #[test]
    fn has_session_only_reads_the_saved_token() {
        let secrets = seq_vault::MemStore::default();
        assert!(!has_session(&secrets));
        save_token(&secrets, &"ab".repeat(32)).unwrap();
        assert!(has_session(&secrets));
        drop_token(&secrets);
        assert!(!has_session(&secrets));
    }
}
