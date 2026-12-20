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
use sequence_core::{sync::Mutex, Store};
use std::io::{Read, Write};
use std::process::Stdio;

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
        let mut c = seq_accounts::oauth::curl_command()?;
        c.args([
            "-q",
            "-sS",
            "--globoff",
            "--max-time",
            "15",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "-H",
            "Accept: application/json",
        ]);
        // Keep the session and provider credentials out of argv and curl's default configuration.
        let mut config = String::new();
        if let Some(t) = token {
            if !t.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("Invalid session".into());
            }
            config.push_str(&format!("header = \"Authorization: Bearer {t}\"\n"));
        }
        if let Some(d) = data {
            c.args(["-H", "Content-Type: application/json"]);
            let escaped = d.replace('\\', "\\\\").replace('"', "\\\"");
            config.push_str(&format!("data-raw = \"{escaped}\"\n"));
        }
        c.args(["--config", "-", "--url", url])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c
            .spawn()
            .map_err(|e| format!("could not start curl: {e}"))?;
        if let Some(mut i) = child.stdin.take() {
            let _ = i.write_all(config.as_bytes());
        }
        let mut out = Vec::new();
        if let Some(o) = child.stdout.take() {
            let _ = o.take(64 * 1024 + 8).read_to_end(&mut out);
        }
        if !child.wait().map_err(e)?.success() || out.is_empty() {
            return Err("the account server did not answer".into());
        }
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

/// The account server's address as this computer may tell the person's other computers (the GitHub Link list): its
/// host, with the port when not 443, for an `https://` address with nothing after the host. Never loopback or an IP
/// literal, which another computer could not reach, and never anything but the host: no session, key or invite.
pub fn public_host(url: &str) -> Option<String> {
    let u = seq_http_bridge::url_allowed(url.trim()).ok()?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
        || !matches!(u.path(), "" | "/")
    {
        return None;
    }
    let h = u.host_str()?;
    // The same names the app's sequence://connect rule takes (desktop/room_links.cjs): DNS labels of 1 to 63 letters,
    // digits and hyphens, never starting or ending with one.
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if h.len() > 253 || !h.split('.').all(label) || h == "localhost" || h.ends_with(".localhost") {
        return None;
    }
    if h.parse::<std::net::Ipv4Addr>().is_ok() || u.port() == Some(0) {
        return None;
    }
    Some(match u.port() {
        Some(p) => format!("{h}:{p}"),
        None => h.to_string(),
    })
}

/// The host of the Nova Connect this computer uses ([`id_url`], as [`public_host`] makes it), for its GitHub Link line.
pub fn connect_host(store: &Store) -> Option<String> {
    id_url(store).and_then(|u| public_host(&u))
}

fn base(store: &Store) -> R<String> {
    let u =
        id_url(store).ok_or("Set the account server first (the setting, or SEQUENCE_ID_URL).")?;
    seq_http_bridge::url_allowed(&u)?;
    Ok(u.trim_end_matches('/').to_string())
}

/// The sign-ins the app knows, in the order it offers them.
const AUTH: [&str; 3] = ["github", "google", "email"];

/// Keep the original array and legacy null on the wire. An unset address opens setup.
#[derive(Debug, PartialEq, serde::Serialize)]
pub enum AuthMethods {
    #[serde(rename = "unset")]
    Unset,
    #[serde(untagged)]
    Legacy,
    #[serde(untagged)]
    Named(Vec<String>),
}

/// Ask the registry for its sign-ins without sending a session.
pub fn auth_methods(store: &Store, http: &dyn IdHttp) -> R<AuthMethods> {
    if id_url(store).is_none() {
        return Ok(AuthMethods::Unset);
    }
    let b = base(store)?;
    let Reply::Ok(v) = call(http, "GET", &format!("{b}/health"), None, None) else {
        return Err("Cannot reach the account server.".into());
    };
    let invalid = "The account server returned an invalid health response.";
    let known = matches!(
        v.get("service").and_then(|s| s.as_str()),
        Some("nova-connect" | "seq-idd")
    );
    if v.get("ok") != Some(&serde_json::Value::Bool(true))
        || v.get("error").is_some()
        || (!known && v.get("service").is_some())
    {
        return Err(invalid.into());
    }
    let Some(auth) = v.get("auth") else {
        return known
            .then_some(AuthMethods::Legacy)
            .ok_or_else(|| invalid.into());
    };
    let named = auth.as_array().ok_or(invalid)?;
    let has = |m: &&str| named.iter().any(|n| n.as_str() == Some(*m));
    Ok(AuthMethods::Named(
        AUTH.into_iter().filter(has).map(String::from).collect(),
    ))
}

/// Settings' registry URL changed (or cleared): the old registry's session token goes first ([`leave_registry`]), so
/// the next server is never sent it, and a session read from the old one grants nothing more.
pub fn switch_registry(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    url: &str,
    peers: Option<&Peers>,
) -> R<()> {
    leave_registry(store, secrets, url)?;
    set_url(store, url)?;
    invalidate(peers);
    Ok(())
}

/// Before another address (or none) replaces the saved one, its session token is deleted. A store that will not delete
/// it keeps the old address; with no credential store here there is no token to delete.
fn leave_registry(store: &Store, secrets: &dyn seq_vault::Store, url: &str) -> R<()> {
    let u = checked(url)?;
    let was = store.kv(URL_KEY).map_err(e)?.unwrap_or_default();
    if was.trim_end_matches('/') == u.trim_end_matches('/') {
        return Ok(());
    }
    match secrets.delete(&seq_vault::name(SESSION_LABEL).map_err(e)?) {
        Ok(()) | Err(seq_vault::VaultError::NoStore(_)) => Ok(()),
        Err(why) => Err(format!("the old session could not be removed: {why}")),
    }
}

fn checked(url: &str) -> R<&str> {
    let u = url.trim();
    if !u.is_empty() {
        seq_http_bridge::url_allowed(u)?;
    }
    Ok(u)
}

/// Set (or, empty, clear) the registry URL; checked by the connectors' https-except-loopback rule.
pub fn set_url(store: &Store, url: &str) -> R<()> {
    store.set_kv(URL_KEY, checked(url)?).map_err(e)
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

/// `has_session` against this machine's own credential store, asked only when `store` names an account server: with
/// none there is no session to use, and on a Mac each read may be a password prompt.
pub fn signed_in(store: &Store) -> bool {
    signed_in_with(store, &*seq_vault::default_store())
}

fn signed_in_with(store: &Store, secrets: &dyn seq_vault::Store) -> bool {
    id_url(store).is_some() && has_session(secrets)
}

// Serialize the local session snapshot and replacement with a refusal's check through deletion.
// Never hold this lock across registry I/O or take it from inside generation().
fn session_lock() -> std::sync::MutexGuard<'static, ()> {
    static SESSION: Mutex<()> = Mutex::new(());
    SESSION.lock().unwrap_or_else(|e| e.into_inner())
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

/// This machine's key only if it already exists: a status read never mints one. A store that refuses is an error,
/// never "no key".
pub(crate) fn stored_identity(keys: &dyn KeyVault) -> R<Option<Identity>> {
    Ok(keys
        .load(MACHINE_KEY_LABEL)?
        .map(|s| Identity::from_seed(&s)))
}

fn nonce(
    http: &dyn IdHttp,
    b: &str,
    token: Option<&str>,
    email: Option<&str>,
    purpose: AttestPurpose,
) -> R<String> {
    match request_nonce(http, b, token, email, purpose) {
        Reply::Ok(v) => v["nonce"]
            .as_str()
            .map(str::to_string)
            .ok_or("the account server gave no nonce".into()),
        Reply::Unauthorized => Err("sign in first".into()),
        Reply::Failed(why) => Err(why),
    }
}

fn request_nonce(
    http: &dyn IdHttp,
    b: &str,
    token: Option<&str>,
    email: Option<&str>,
    purpose: AttestPurpose,
) -> Reply {
    let mut body = serde_json::json!({"purpose": purpose.as_str()});
    if let Some(email) = email {
        body["email"] = email.into();
    }
    call(http, "POST", &format!("{b}/v1/nonce"), token, Some(&body))
}

fn att(person_id: &str, me: &Identity, nonce: &str, purpose: AttestPurpose) -> Attestation {
    signed(
        person_id,
        me,
        nonce,
        purpose,
        crate::peers::devices::default_device_name(),
    )
}

fn signed(
    person_id: &str,
    me: &Identity,
    nonce: &str,
    purpose: AttestPurpose,
    name: String,
) -> Attestation {
    let key = me.key();
    let at = seq_id::now();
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

/// Each peer runtime's Connect generation ends when its session is replaced, lost or unreadable,
/// or the registry changes. Clear and publish the allowlist under the same lock so an in-flight
/// read cannot admit a computer after its session ends.
static GENERATIONS: sequence_core::sync::Mutex<
    Vec<(
        std::sync::Weak<crate::peers::commands::PeersApp>,
        Generation,
    )>,
> = sequence_core::sync::Mutex::new(Vec::new());

#[derive(Default)]
struct Generation {
    n: u64,
    /// The last read under this generation found a session it could read, so the background check ([`watch`]) reads
    /// the account again. Off until then: signed out, refused by the credential store or with no account server, a
    /// timer reading the store only asks the person for their password again and again.
    watch: bool,
}

fn generation<T>(p: &Peers, f: impl FnOnce(&mut Generation) -> T) -> T {
    let mut all = GENERATIONS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(w, _)| w.strong_count() > 0);
    let at = match all
        .iter()
        .position(|(w, _)| std::ptr::eq(w.as_ptr(), std::sync::Arc::as_ptr(p)))
    {
        Some(at) => at,
        None => {
            all.push((std::sync::Arc::downgrade(p), Generation::default()));
            all.len() - 1
        }
    };
    f(&mut all[at].1)
}

/// End this computer's Connect session: nobody stays admitted, no status read already started may admit anyone, and
/// the account's relay closes.
pub fn invalidate(peers: Option<&Peers>) {
    if let Some(p) = peers {
        generation(p, |g| {
            g.n += 1;
            g.watch = false;
            clear_admission(p);
        });
    }
}

fn clear_admission(p: &Peers) {
    p.connect.update(&[]);
    let _ = p.with_quiet(|m| {
        m.set_account_relay(None);
        Ok(())
    });
}

const ACCOUNT_CHANGED: &str = "The account changed while it was read. Try again.";

/// Whether the background check reads the account for this runtime: only once a read found a readable session.
fn watching(p: &Peers) -> bool {
    generation(p, |g| g.watch)
}

/// No session or no account server: nobody stays admitted, and the background check stops reading until a read the
/// person makes finds a session again.
fn signed_out(store: &Store, peers: Option<&Peers>) -> AccountStatus {
    invalidate(peers);
    unsigned(store)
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
    status_with(store, secrets, keys, http, || peers)
}

fn status_with<'a>(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    current_peers: impl Fn() -> Option<&'a Peers>,
) -> R<AccountStatus> {
    let session = session_lock();
    let peers = current_peers();
    let started = peers.map(|p| generation(p, |g| g.n));
    let Some(b) = id_url(store)
        .filter(|u| seq_http_bridge::url_allowed(u).is_ok())
        .map(|u| u.trim_end_matches('/').to_string())
    else {
        return Ok(signed_out(store, peers));
    };
    // A session that cannot be read admits nobody until it can.
    let Some(t) = token(secrets).inspect_err(|_| invalidate(peers))? else {
        return Ok(signed_out(store, peers));
    };
    // A readable session is watched from here, through an outage too; admission still waits for the server's word.
    if let Some(p) = peers {
        generation(p, |g| g.watch |= started == Some(g.n));
    }
    drop(session);
    let still_current = || peers.map(|p| generation(p, |g| g.n)) == started;
    let unauthorized = || {
        let _session = session_lock();
        // A second read may have started peers and admitted the same session during I/O.
        // Only a refusal for the saved session can revoke that admission.
        let live = current_peers();
        if !still_current()
            || token(secrets).inspect_err(|_| invalidate(live))?.as_ref() != Some(&t)
        {
            return Err(ACCOUNT_CHANGED.into());
        }
        invalidate(live);
        drop_token(secrets);
        Ok(unsigned(store))
    };
    let v = match call(http, "GET", &format!("{b}/v1/session"), Some(&t), None) {
        Reply::Ok(v) => v,
        Reply::Unauthorized => return unauthorized(),
        Reply::Failed(why) => return Err(why),
    };
    let person: Person = serde_json::from_value(v["person"].clone()).map_err(e)?;
    let machines: Vec<Machine> =
        match call(http, "GET", &format!("{b}/v1/machines"), Some(&t), None) {
            Reply::Ok(v) => serde_json::from_value(v["machines"].clone()).map_err(e)?,
            Reply::Unauthorized => return unauthorized(),
            Reply::Failed(why) => return Err(why),
        };
    let me = stored_identity(keys).inspect_err(|_| {
        let _session = session_lock();
        if still_current() {
            invalidate(peers);
        }
    })?;
    let mine = me
        .as_ref()
        .and_then(|id| machines.iter().find(|m| m.key == id.key()).cloned());
    let mut bound = mine
        .as_ref()
        .is_some_and(|m| m.state == MachineState::Active && v["machine"] == m.key.to_hex());
    if !bound && matches!(&mine, Some(m) if m.state == MachineState::Active) {
        if let Some(me) = &me {
            let challenge = match request_nonce(http, &b, Some(&t), None, AttestPurpose::Bind) {
                Reply::Unauthorized => return unauthorized(),
                Reply::Ok(v) => v,
                Reply::Failed(_) => serde_json::Value::Null,
            };
            if let Some(n) = challenge["nonce"].as_str() {
                let a = att(&person.id, me, n, AttestPurpose::Bind);
                bound = match call(
                    http,
                    "POST",
                    &format!("{b}/v1/session/bind"),
                    Some(&t),
                    Some(&serde_json::json!({"attestation": a})),
                ) {
                    Reply::Unauthorized => return unauthorized(),
                    Reply::Ok(v) => v["machine"] == me.key().to_hex(),
                    Reply::Failed(_) => false,
                };
            }
        }
    }
    let mut devices = vec![];
    if let Some(p) = peers.filter(|p| p.running()) {
        let allowed = machines
            .iter()
            .filter(|m| bound && m.state == MachineState::Active)
            .map(|m| m.key)
            .collect::<Vec<_>>();
        // Only for the session and registry it read: a sign-out, a registry change or a lost session since it
        // started means this answer grants nothing, and the account is read again.
        let same_registry = id_url(store).is_some_and(|u| u.trim_end_matches('/') == b);
        // The account server is the circle's relay too (one Nova Connect address), for the computers it holds active.
        let relay = (crate::peers::ws_net::from_account(&b))
            .filter(|_| bound)
            .map(|url| (url, allowed.clone()));
        let current = same_registry
            && generation(p, |g| {
                let current = started == Some(g.n);
                if current {
                    p.connect.update(&allowed);
                    let _ = p.with_quiet(|m| {
                        m.set_account_relay(relay);
                        Ok(())
                    });
                }
                current
            });
        if !current {
            return Err(ACCOUNT_CHANGED.into());
        }
        let now = now_ms();
        if let Some(m) = &mine {
            match m.state {
                MachineState::Active if bound => {
                    if let Some(circle) = &m.circle {
                        // The account's word, applied to the device circle; a bad blob does not break status.
                        let _ = p.with(|machine| machine.account_take_circle(circle, now));
                    }
                }
                MachineState::Revoked => {
                    let _ = p.with(|machine| machine.account_dropped());
                }
                MachineState::Active | MachineState::Pending => {}
            }
        }
        if let (true, Some(me), Some(mine)) = (bound, me.as_ref(), mine.as_ref()) {
            let hint = p.with_quiet(|m| {
                // The hint counts the iroh relays only, never the circle's WebSocket one.
                let relays: Vec<_> = (m.net.relay_list().into_iter())
                    .filter(|r| !crate::peers::ws_net::is_ws(&r.url))
                    .collect();
                let members = m.answering_keys();
                for row in &machines {
                    if row.state != MachineState::Active
                        || !members.contains(&row.key)
                        || row.relay_hint == 0
                    {
                        continue;
                    }
                    if let Some(relay) = relays.get(usize::from(row.relay_hint) - 1) {
                        let mut addr = m.dev.addrs.get(&row.key).cloned().unwrap_or_default();
                        if addr.relay.as_ref() != Some(&relay.url) {
                            addr.relay = Some(relay.url.clone());
                            m.learn_addr(row.key, addr);
                            m.net.keep(row.key);
                        }
                    }
                }
                Ok(m.net.relay_hint())
            })?;
            if hint != 0 && hint != mine.relay_hint {
                let n = nonce(http, &b, Some(&t), None, AttestPurpose::Relay)?;
                let a = signed(&person.id, me, &n, AttestPurpose::Relay, hint.to_string());
                answered(call(
                    http,
                    "POST",
                    &format!("{b}/v1/machines/relay"),
                    Some(&t),
                    Some(&serde_json::json!({"attestation":a})),
                ))?;
            }
        }
        devices = p
            .with_quiet(|machine| {
                let list = machine.device_list();
                Ok(machines
                    .iter()
                    .map(|row| {
                        let hex = row.key.to_hex();
                        let r =
                            (list.devices.iter()).find(|d| !d.this && !d.remote && d.key == hex);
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
    // A read without peers predates the refresh that established their admission.
    if !still_current() || (peers.is_none() && current_peers().is_some()) {
        return Err(ACCOUNT_CHANGED.into());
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
    signin_finish_with(store, secrets, keys, http, events, || peers, email, code)
}

#[allow(clippy::too_many_arguments)]
fn signin_finish_with<'a>(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    current_peers: impl Fn() -> Option<&'a Peers>,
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
    enroll(store, secrets, keys, http, events, current_peers, v)
}

fn answered(reply: Reply) -> R<serde_json::Value> {
    match reply {
        Reply::Ok(v) => Ok(v),
        Reply::Unauthorized => Err("sign in again".into()),
        Reply::Failed(why) => Err(why),
    }
}

fn approval(person: &str, me: &Identity, n: &str, key: &str, circle: Option<&str>) -> Attestation {
    signed(
        person,
        me,
        n,
        AttestPurpose::Admit,
        seq_id::admission_digest(key, circle),
    )
}

struct Enrollment {
    server: String,
    session: String,
    person: String,
    key: KeyId,
    registration: Option<String>,
    first: bool,
}

fn prepare_enrollment(
    b: String,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    v: serde_json::Value,
) -> R<(Enrollment, Identity)> {
    let person: Person = serde_json::from_value(v["person"].clone()).map_err(e)?;
    let t = v["session"].as_str().ok_or("the sign-in gave no session")?;
    let me = seq_peer::id::machine_identity(keys).map_err(e)?;
    let current = answered(call(
        http,
        "GET",
        &format!("{b}/v1/machines"),
        Some(t),
        None,
    ))?;
    let machines: Vec<Machine> = serde_json::from_value(current["machines"].clone()).map_err(e)?;
    let registration = match machines.iter().find(|m| m.key == me.key()).map(|m| m.state) {
        Some(MachineState::Revoked) => return Err("This computer has been revoked".into()),
        Some(MachineState::Active) => None,
        _ => Some(nonce(http, &b, Some(t), None, AttestPurpose::Register)?),
    };
    let plan = Enrollment {
        server: b,
        session: t.into(),
        person: person.id,
        key: me.key(),
        registration,
        first: machines.iter().all(|m| m.state == MachineState::Pending),
    };
    Ok((plan, me))
}

fn enroll<'a>(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    current_peers: impl Fn() -> Option<&'a Peers>,
    v: serde_json::Value,
) -> R<AccountStatus> {
    let prepared = prepare_enrollment(base(store)?, keys, http, v)?;
    commit_enrollment(store, secrets, keys, http, events, current_peers, prepared)
}

fn commit_enrollment<'a>(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    current_peers: impl Fn() -> Option<&'a Peers>,
    (plan, me): (Enrollment, Identity),
) -> R<AccountStatus> {
    let b = plan.server;
    let t = plan.session.as_str();
    if let Some(n) = plan.registration {
        let a = att(&plan.person, &me, &n, AttestPurpose::Register);
        answered(call(
            http,
            "POST",
            &format!("{b}/v1/machines"),
            Some(t),
            Some(&serde_json::json!({"attestation":a})),
        ))?;
        // With nothing active this may be the account's first computer. The registry decides (the earliest
        // registration still renewed, so one lost before it admitted itself does not hold the place); when it
        // refuses, this computer waits to be admitted and the status says so.
        if plan.first {
            let n = nonce(http, &b, Some(t), None, AttestPurpose::Admit)?;
            let key = me.key().to_hex();
            let a = approval(&plan.person, &me, &n, &key, None);
            if let Reply::Unauthorized = call(
                http,
                "POST",
                &format!("{b}/v1/machines/admit"),
                Some(t),
                Some(&serde_json::json!({"key":key,"attestation":a})),
            ) {
                return Err("sign in again".into());
            }
        }
    }
    {
        let _session = session_lock();
        save_token(secrets, t)?;
        invalidate(current_peers());
    }
    let s = status_with(store, secrets, keys, http, current_peers)?;
    changed(events, &s);
    Ok(s)
}

/// The human check before an admission: `code` must be the whole 96-bit fingerprint the new computer shows for
/// `key`, as the person typed it there. Every admit entry point asks this before it asks the registry anything.
pub fn check_code(key: &KeyId, code: &str) -> R<()> {
    if key.matches_fingerprint(code) {
        return Ok(());
    }
    Err("That code is not the one the new computer shows. Check it on that computer and type it again.".into())
}

/// "Admit" on a trusted computer: a pending machine becomes active, and this computer links it into the
/// device circle — the signed circle goes with the admit for the new machine to take. With peers off the
/// admit still stands (the device side simply has nothing to link into yet). `code` is what the person typed from
/// the new computer's screen: unless it is that computer's whole fingerprint nothing is asked of the registry, so a
/// look-alike row a phished session registered is never admitted by a click.
#[allow(clippy::too_many_arguments)]
pub fn admit(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    peers: Option<&Peers>,
    key: &str,
    code: &str,
) -> R<AccountStatus> {
    let (b, t) = bound(store, secrets)?;
    let k = KeyId::from_hex(key).ok_or("Invalid machine key")?;
    check_code(&k, code)?;
    let me = match stored_identity(keys) {
        Ok(Some(me)) => me,
        Ok(None) => return Err("Missing machine key".into()),
        Err(why) => {
            invalidate(peers);
            return Err(why);
        }
    };
    let current = status(store, secrets, keys, http, peers)?;
    if !current.bound {
        return Err("Admit from an active computer".into());
    }
    let target = current
        .machines
        .iter()
        .find(|m| m.key == k && m.state == MachineState::Pending)
        .ok_or("That computer is not waiting")?;
    let n = nonce(http, &b, Some(&t), None, AttestPurpose::Admit)?;
    let now = now_ms();
    // Sign a proposed circle without granting local access before the registry accepts it.
    let circle = peers
        .filter(|p| p.running())
        .map(|p| {
            p.with_quiet(|m| {
                if m.key() != me.key() {
                    return Err("Wrong machine key".into());
                }
                let mut c =
                    m.social.circle().cloned().unwrap_or_else(|| {
                        seq_peer::circle::Circle::found(&me, &m.device_name(), now)
                    });
                if !c.is_member(&k) {
                    c.add(&me, k, &target.name, now)
                        .map_err(|_| "Cannot add computer to circle")?;
                }
                crate::json_to_string(c.entries()).map_err(e)
            })
        })
        .transpose()?;
    let proof = approval(&target.person_id, &me, &n, key, circle.as_deref());
    answered(call(
        http,
        "POST",
        &format!("{b}/v1/machines/admit"),
        Some(&t),
        Some(&serde_json::json!({"key":key,"circle":circle,"attestation":proof})),
    ))?;
    if let Some(p) = peers.filter(|p| p.running()) {
        p.with(|m| m.account_admit_computer(k, &target.name, now))?;
    }
    let s = status(store, secrets, keys, http, peers)?;
    changed(events, &s);
    Ok(s)
}

/// "Allow" on a trusted computer for a waiting computer this one already links (the person's GitHub account linked
/// them, or a typed pairing code did): that link proved the key, so the person types no code. Any other waiting
/// computer is refused before the registry is asked; it still needs its code or Add a device.
pub fn allow_linked(
    store: &Store,
    secrets: &dyn seq_vault::Store,
    keys: &dyn KeyVault,
    http: &dyn IdHttp,
    events: &dyn Events,
    peers: Option<&Peers>,
    key: &str,
) -> R<AccountStatus> {
    let k = KeyId::from_hex(key).ok_or("Invalid machine key")?;
    let linked = (peers.filter(|p| p.running()))
        .and_then(|p| {
            p.with_quiet(|m| Ok(m.social.is_device(&k) && !m.social.is_remote(&k)))
                .ok()
        })
        .unwrap_or(false);
    if !linked {
        return Err(
            "This computer is not linked here yet. Type the code it shows, or use Add a device."
                .into(),
        );
    }
    admit(
        store,
        secrets,
        keys,
        http,
        events,
        peers,
        key,
        &k.fingerprint(),
    )
}

/// "Remove" on a trusted computer (a lost laptop): the machine is un-registered, and this computer ends
/// its link — the removal enters the device circle and reaches every member. The registry takes it only with this
/// computer's fresh signature over the removal, so a session token alone removes nothing.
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
    let me = match stored_identity(keys) {
        Ok(Some(me)) => me,
        Ok(None) => return Err("Missing machine key".into()),
        Err(why) => {
            invalidate(peers);
            return Err(why);
        }
    };
    let current = status(store, secrets, keys, http, peers)?;
    let person = current
        .person
        .filter(|_| current.bound)
        .ok_or("Remove it from an active computer")?;
    let n = nonce(http, &b, Some(&t), None, AttestPurpose::Revoke)?;
    let proof = signed(
        &person.id,
        &me,
        &n,
        AttestPurpose::Revoke,
        seq_id::revocation_digest(key),
    );
    match call(
        http,
        "POST",
        &format!("{b}/v1/machines/revoke"),
        Some(&t),
        Some(&serde_json::json!({"key": key, "attestation": proof})),
    ) {
        Reply::Failed(why) => return Err(why),
        Reply::Unauthorized => return Err("sign in again".into()),
        _ => {}
    }
    if let Some(p) = peers.filter(|p| p.running()) {
        p.connect.remove(key);
        p.with(|m| {
            m.unlink(key, now_ms())?;
            m.rotate_device_channels();
            Ok(())
        })?;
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
    peers: Option<&Peers>,
) -> R<()> {
    // Admission ends before the server is told, and again once the token is gone: no read that started with it may
    // admit anyone after this returns.
    invalidate(peers);
    let mut why = None;
    if let (Ok(b), Ok(Some(t))) = (base(store), token(secrets)) {
        if let Reply::Failed(w) = call(http, "POST", &format!("{b}/v1/signout"), Some(&t), None) {
            why = Some(w);
        }
    }
    {
        let _session = session_lock();
        drop_token(secrets);
        invalidate(peers);
    }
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
    pub(crate) fn account_peers(&self) -> Option<Peers> {
        self.current_peers().cloned()
    }

    fn current_peers(&self) -> Option<&Peers> {
        self.live.get()?.peers.get()
    }

    /// The registry URL in effect and where it came from (`env`, `setting`, or `none`). With none, `found` is the host
    /// of the Nova Connect another of the person's linked computers uses (GitHub Link,
    /// [`crate::peers::github_link::connect_found`]), for the app to offer: never saved here without the person's yes.
    pub fn account_url(&self) -> R<serde_json::Value> {
        let saved = self.store.lock().unwrap().kv(URL_KEY);
        let env = std::env::var("SEQUENCE_ID_URL")
            .ok()
            .filter(|u| !u.is_empty());
        let setting = saved.as_ref().ok().cloned().flatten();
        let (url, from) = match (env, setting.filter(|u| !u.is_empty())) {
            (Some(u), _) => (Some(u), "env"),
            (None, Some(u)) => (Some(u), "setting"),
            (None, None) => (None, "none"),
        };
        // Only when the store said there is none: one it could not read may hold a server the offer would replace.
        let found = (self.account_peers())
            .filter(|_| url.is_none() && saved.is_ok())
            .and_then(|p| {
                p.with_quiet(|m| Ok(crate::peers::github_link::connect_found(m)))
                    .ok()
            })
            .flatten();
        let mut v = serde_json::json!({"url": url, "from": from});
        if let Some(host) = found {
            v["found"] = host.into();
        }
        Ok(v)
    }

    /// Settings field for the registry URL ("" clears it).
    pub fn account_set_url(&self, url: &str) -> R<()> {
        // A keychain may ask the person before it deletes, so the old session goes before the chat writer is held;
        // switch_registry's own check then finds nothing left to delete.
        let secrets = seq_vault::default_store();
        self.registry_read(|store| leave_registry(store, &*secrets, url))?;
        switch_registry(
            &self.store.lock().unwrap(),
            &*secrets,
            url,
            self.account_peers().as_ref(),
        )
    }

    /// Connect's sign-in buttons: the sign-ins the account server set up ([`auth_methods`]). Run it off the UI thread.
    pub fn account_auth(&self) -> R<AuthMethods> {
        self.registry_read(|store| auth_methods(store, &CurlId))
    }

    /// The account section's state, read by the same rule as Connect's ([`refresh`]).
    pub fn account_status(&self) -> R<AccountStatus> {
        refresh(self)
    }

    /// "Send sign-in code".
    pub fn account_signin_start(&self, email: &str) -> R<()> {
        self.registry_read(|store| signin_start(store, &CurlId, email))
    }

    /// "Sign in" with the emailed code; also registers this computer and admits it when it is the first.
    /// Run it off the UI thread (curl).
    pub fn account_signin_finish(&self, email: &str, code: &str) -> R<AccountStatus> {
        self.registry_read(|store| {
            signin_finish_with(
                store,
                &*seq_vault::default_store(),
                &crate::peers::vault::OsVault,
                &CurlId,
                &*self.events,
                || self.current_peers(),
                email,
                code,
            )
        })
    }

    /// Allow a waiting computer this one already links ([`allow_linked`]).
    pub fn account_allow_linked(&self, key: &str) -> R<AccountStatus> {
        self.registry_read(|store| {
            allow_linked(
                store,
                &*seq_vault::default_store(),
                &crate::peers::vault::OsVault,
                &CurlId,
                &*self.events,
                self.account_peers().as_ref(),
                key,
            )
        })
    }

    /// "Admit" beside a pending computer, on one the account already trusts.
    pub fn account_admit(&self, key: &str, code: &str) -> R<AccountStatus> {
        self.registry_read(|store| {
            admit(
                store,
                &*seq_vault::default_store(),
                &crate::peers::vault::OsVault,
                &CurlId,
                &*self.events,
                self.account_peers().as_ref(),
                key,
                code,
            )
        })
    }

    /// "Remove" beside an active computer (a lost laptop), on one the account already trusts.
    pub fn account_revoke(&self, key: &str) -> R<AccountStatus> {
        self.registry_read(|store| {
            revoke(
                store,
                &*seq_vault::default_store(),
                &crate::peers::vault::OsVault,
                &CurlId,
                &*self.events,
                self.account_peers().as_ref(),
                key,
            )
        })
    }

    /// "Sign out everywhere".
    pub fn account_signout(&self) -> R<()> {
        let peers = self.account_peers();
        self.registry_read(|store| {
            signout(
                store,
                &*seq_vault::default_store(),
                &CurlId,
                &*self.events,
                peers.as_ref(),
            )
        })
    }
}

/// One in-memory login per authenticated bridge. The GitHub device grant stays here.
#[derive(Default)]
pub struct Login {
    current: Mutex<Attempt>,
}

#[derive(Default)]
struct Attempt {
    github: Option<String>,
    challenge: Option<Challenge>,
    prepared: Option<(Enrollment, i64)>,
}

#[derive(Default)]
struct Challenge {
    server: String,
    expires: i64,
    flow: Option<Flow>,
}
enum Flow {
    GitHub {
        code: String,
        interval: i64,
        next: i64,
    },
    Google,
    Email(String),
}

impl Challenge {
    fn start(
        &mut self,
        http: &dyn IdHttp,
        b: &str,
        provider: &str,
        email: Option<&str>,
        now: i64,
    ) -> R<serde_json::Value> {
        use serde_json::json;
        self.flow = None;
        self.server = b.into();
        self.expires = now + seq_id::CODE_MS;
        match provider {
            "github" => {
                let v = answered(call(
                    http,
                    "POST",
                    &format!("{b}/v1/signin/github/device"),
                    None,
                    Some(&json!({})),
                ))?;
                let interval = v["interval"]
                    .as_i64()
                    .filter(|x| (1..=3600).contains(x))
                    .ok_or("Invalid poll interval")?;
                let expires = v["expires_in"]
                    .as_i64()
                    .filter(|x| (1..=3600).contains(x))
                    .ok_or("Invalid code lifetime")?;
                let code = v["device_code"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Missing device grant")?;
                let user = v["user_code"]
                    .as_str()
                    .filter(|s| {
                        s.len() <= 32
                            && !s.is_empty()
                            && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    })
                    .ok_or("Invalid user code")?;
                if v["verification_uri"] != "https://github.com/login/device" {
                    return Err("Invalid GitHub verification URL".into());
                }
                self.expires = now + expires * 1000;
                self.flow = Some(Flow::GitHub {
                    code: code.into(),
                    interval,
                    next: now + interval * 1000,
                });
                Ok(
                    json!({"provider":provider,"verification_uri":v["verification_uri"],"user_code":user,"interval":interval,"expires_in":expires}),
                )
            }
            "google" => {
                let v = answered(call(
                    http,
                    "GET",
                    &format!("{b}/v1/signin/google/client"),
                    None,
                    None,
                ))?;
                let id = v["client_id"]
                    .as_str()
                    .ok_or("Google sign-in unavailable")?;
                self.flow = Some(Flow::Google);
                Ok(json!({"provider":provider,"client_id":id}))
            }
            "email" => {
                let email = email.ok_or("Enter an email")?;
                answered(call(
                    http,
                    "POST",
                    &format!("{b}/v1/signin/code"),
                    None,
                    Some(&json!({"email":email})),
                ))?;
                self.flow = Some(Flow::Email(email.into()));
                Ok(json!({"provider":provider}))
            }
            _ => Err("Unknown sign-in provider".into()),
        }
    }

    fn poll(
        &mut self,
        http: &dyn IdHttp,
        b: &str,
        input: Option<&str>,
        now: i64,
    ) -> R<serde_json::Value> {
        use serde_json::json;
        if self.server != b || now >= self.expires {
            return Err("Start sign-in again".into());
        }
        let reply = match self.flow.as_mut().ok_or("Start sign-in first")? {
            Flow::GitHub {
                code,
                interval,
                next,
            } => {
                if now < *next {
                    return Ok(json!({"pending":true,"interval":(*next-now+999)/1000}));
                }
                *next = now + *interval * 1000;
                let v = answered(call(
                    http,
                    "POST",
                    &format!("{b}/v1/signin/github/poll"),
                    None,
                    Some(&json!({"device_code":code})),
                ))?;
                if v["pending"] == true {
                    if let Some(i) = v["interval"].as_i64().filter(|n| (1..=3600).contains(n)) {
                        *interval = (*interval).max(i)
                    }
                    *next = now + *interval * 1000;
                    return Ok(json!({"pending":true,"interval":interval}));
                }
                v
            }
            Flow::Google => answered(call(
                http,
                "POST",
                &format!("{b}/v1/signin/google"),
                None,
                Some(&json!({"credential":input.ok_or("Missing Google ID token")?})),
            ))?,
            Flow::Email(email) => answered(call(
                http,
                "POST",
                &format!("{b}/v1/signin"),
                None,
                Some(&json!({"email":email,"code":input.ok_or("Missing email code")?})),
            ))?,
        };
        self.flow = None;
        Ok(reply)
    }
}

pub enum Signin {
    Pending(serde_json::Value),
    Complete(Box<AccountStatus>),
}

impl Api {
    /// Avoid holding the chat writer while the registry answers. The account calls only read the store.
    pub(crate) fn registry_read<T>(&self, f: impl FnOnce(&Store) -> R<T>) -> R<T> {
        if let Some(path) = &self.trace_db_path {
            return f(&Store::open_read_only(path).map_err(e)?);
        }
        f(&*self.store.lock().map_err(e)?)
    }
}

/// The background Connect check: [`refresh`], but only while the last read found a readable session. Otherwise `None`,
/// with neither the credential store nor the account server asked: a session that ended, a store that refused and no
/// account server at all each leave nothing to check until the person signs in or reads the account again.
pub fn watch(api: &Api) -> Option<R<AccountStatus>> {
    let p = api.account_peers()?;
    watching(&p).then(|| refresh(api))
}

/// Refresh Connect without blocking writes to the chat database during registry I/O.
pub fn refresh(api: &Api) -> R<AccountStatus> {
    let peers = api.account_peers();
    refresh_with(peers.as_ref(), || {
        api.registry_read(|store| {
            status_with(
                store,
                &*seq_vault::default_store(),
                &crate::peers::vault::OsVault,
                &CurlId,
                || api.current_peers(),
            )
        })
    })
}

fn refresh_with(
    peers: Option<&Peers>,
    read: impl FnOnce() -> R<AccountStatus>,
) -> R<AccountStatus> {
    let started = peers.map(|p| generation(p, |g| g.n));
    let result = read();
    if let Some(p) = peers.filter(|_| !matches!(&result, Ok(s) if s.bound)) {
        generation(p, |g| {
            if started == Some(g.n) {
                clear_admission(p);
            }
        });
    }
    result
}

impl Login {
    pub fn signin_start(
        &self,
        api: &Api,
        provider: &str,
        email: Option<&str>,
    ) -> R<serde_json::Value> {
        let mut current = self.current.lock().map_err(e)?;
        *current = Attempt::default();
        let mut challenge = Challenge::default();
        let mut reply = challenge.start(
            &CurlId,
            &api.registry_read(base)?,
            provider,
            email,
            seq_id::now(),
        )?;
        if provider == "github" {
            let id = getrandom::u64().map_err(e)?.to_string();
            reply["attempt"] = serde_json::json!(id);
            current.github = Some(id);
        }
        current.challenge = Some(challenge);
        Ok(reply)
    }

    pub fn cancel_github(&self, attempt: &str) -> R<()> {
        let mut current = self.current.lock().map_err(e)?;
        if current.github.as_deref() == Some(attempt) {
            *current = Attempt::default();
        }
        Ok(())
    }

    /// A registry switch or logout must not overlap the first write through the session save.
    pub fn registry_change<T>(&self, change: impl FnOnce() -> R<T>) -> R<T> {
        let mut current = self.current.lock().map_err(e)?;
        if current.github.is_some() {
            *current = Attempt::default();
        }
        change()
    }

    pub fn signin_poll(
        &self,
        api: &Api,
        input: Option<&str>,
        attempt: Option<&str>,
        phase: Option<&str>,
    ) -> R<Signin> {
        let mut current = self.current.lock().map_err(e)?;
        let poll = |challenge: &mut Challenge| {
            challenge.poll(&CurlId, &api.registry_read(base)?, input, seq_id::now())
        };
        let keys = &crate::peers::vault::OsVault;
        let Some(id) = attempt else {
            if current.github.is_some() || phase.is_some() {
                return Err("Missing sign-in attempt".into());
            }
            let v = poll(current.challenge.as_mut().ok_or("Start sign-in first")?)?;
            if v["pending"] == true {
                return Ok(Signin::Pending(v));
            }
            current.challenge = None;
            return api.registry_read(|store| {
                enroll(
                    store,
                    &*seq_vault::default_store(),
                    keys,
                    &CurlId,
                    &*api.events,
                    || api.current_peers(),
                    v,
                )
                .map(Box::new)
                .map(Signin::Complete)
            });
        };
        let check = |current: &Attempt| -> R<()> {
            if current.github.as_deref() != Some(id) {
                return Err("Sign-in cancelled".into());
            }
            Ok(())
        };
        check(&current)?;
        if !matches!(phase, None | Some("prepare" | "commit")) {
            return Err("Unknown sign-in phase".into());
        }
        if phase != Some("commit") {
            // One poll owns the grant. Cancel and retry can retire its id during either wait.
            let mut challenge = current.challenge.take().ok_or("Already polling")?;
            drop(current);
            let reply = poll(&mut challenge);
            current = self.current.lock().map_err(e)?;
            check(&current)?;
            let v = match reply {
                Ok(v) if v["pending"] != true => v,
                other => {
                    current.challenge = Some(challenge);
                    return other.map(Signin::Pending);
                }
            };
            drop(current);
            let prepared = api.registry_read(base).and_then(|server| {
                if server != challenge.server || seq_id::now() >= challenge.expires {
                    return Err("Start sign-in again".into());
                }
                prepare_enrollment(server, keys, &CurlId, v).map(|(plan, _)| plan)
            });
            current = self.current.lock().map_err(e)?;
            check(&current)?;
            current.prepared = Some((prepared?, challenge.expires));
            if phase == Some("prepare") {
                return Ok(Signin::Pending(
                    serde_json::json!({"pending":true,"ready":true,"interval":0}),
                ));
            }
        }
        let (plan, expires) = current.prepared.take().ok_or("Sign-in not ready")?;
        current.github = None;
        // Keep the lock from the final identity check through registration, save and notification.
        let me = stored_identity(keys)?
            .filter(|me| me.key() == plan.key)
            .ok_or("Start sign-in again")?;
        api.registry_read(|store| {
            if plan.server != base(store)? || seq_id::now() >= expires {
                return Err("Start sign-in again".into());
            }
            commit_enrollment(
                store,
                &*seq_vault::default_store(),
                keys,
                &CurlId,
                &*api.events,
                || api.current_peers(),
                (plan, me),
            )
            .map(Box::new)
            .map(Signin::Complete)
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::NoEvents;
    use seq_id::Mailer;
    use sequence_core::sync::Mutex;
    use std::net::TcpStream;
    use std::sync::Arc;

    /// What a computer tells the person's others about its Nova Connect is the host of an https address with nothing
    /// after it: never a loopback or IP address another computer cannot reach, a user, a path, a query or a fragment.
    #[test]
    fn only_a_public_https_host_is_told_to_the_other_computers() {
        let long_ok = format!("https://{}.example.com", "a".repeat(63));
        let long_label = format!("https://{}.example.com", "a".repeat(64));
        for (url, host) in [
            (
                "https://nova-connect.home.workers.dev",
                "nova-connect.home.workers.dev",
            ),
            (
                "https://Nova-Connect.Home.Workers.Dev/",
                "nova-connect.home.workers.dev",
            ),
            (" https://id.example.com:8443 ", "id.example.com:8443"),
            ("https://id.example.com:443", "id.example.com"),
            ("https://a1-b2.example.com", "a1-b2.example.com"),
            (long_ok.as_str(), &long_ok[8..]),
        ] {
            assert_eq!(public_host(url).as_deref(), Some(host), "{url}");
        }
        for url in [
            "http://localhost:8787",
            "http://127.0.0.1:8787",
            "https://localhost",
            "https://127.0.0.1",
            "https://[::1]:8443",
            "https://203.0.113.7",
            "http://id.example.com",
            "https://rae@id.example.com",
            "https://id.example.com/nova",
            "https://id.example.com/?s=1",
            "https://id.example.com/#invite",
            "https://a\"b.example.com",
            "",
            "id.example.com",
            // What the app's own sequence://connect rule refuses (desktop/room_links.cjs): DNS labels of 1 to 63
            // characters that neither start nor end with a hyphen, and a real port.
            "https://-a.example.com",
            "https://a-.example.com",
            "https://a..example.com",
            "https://id.example.com.",
            long_label.as_str(),
            "https://id.example.com:0",
        ] {
            assert_eq!(public_host(url), None, "{url}");
        }
    }

    /// With no server set, `account_url` names the Nova Connect a linked computer uses, as the GitHub Link round left it
    /// in this computer's peer store; with one saved here it names none, so a saved server is never second-guessed.
    #[test]
    fn with_no_server_set_account_url_names_the_connect_a_linked_computer_uses() {
        if std::env::var_os("SEQUENCE_ID_URL").is_some() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let (hub, _) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let store = Arc::new(Mutex::new(
            Store::open(dir.path().join("store.db")).unwrap(),
        ));
        let api = Api {
            store: store.clone(),
            trace_db_path: None,
            hub: hub.clone(),
            socket: dir.path().join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(NoEvents),
            live: Default::default(),
        };
        let none = serde_json::json!({"url": null, "from": "none"});
        assert_eq!(
            api.account_url().unwrap(),
            none,
            "no peers running: nothing found"
        );
        let live = crate::live::Live::new_in(
            store,
            hub,
            Arc::default(),
            dir.path().join("approvals.sock"),
            dir.path().join("seqd-not-built.exe"),
            Arc::new(NoEvents),
            dir.path().join("data"),
            dir.path().join("home"),
            Box::new(Vec::new),
        );
        let net = crate::peers::net::MemNetwork::new();
        let mut m = crate::peers::github_link::fake::machine(&net, "Laptop");
        (m.save(
            crate::peers::github_link::CONNECT_FOUND,
            &Some("nova-connect.home.workers.dev"),
        ))
        .unwrap();
        assert!(live
            .peers
            .set(Arc::new(crate::peers::commands::PeersApp::on(m)))
            .is_ok());
        assert!(api.live.set(live).is_ok());
        assert_eq!(
            api.account_url().unwrap(),
            serde_json::json!({"url": null, "from": "none", "found": "nova-connect.home.workers.dev"})
        );
        set_url(&api.store.lock().unwrap(), "https://id.example.com").unwrap();
        assert_eq!(
            api.account_url().unwrap(),
            serde_json::json!({"url": "https://id.example.com", "from": "setting"}),
            "a saved server: nothing offered over it"
        );
    }

    #[derive(Clone, Default)]
    pub(crate) struct SentMail(Arc<Mutex<Vec<(String, String)>>>);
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
    pub(crate) fn boot() -> (u16, SentMail) {
        boot_on(seq_id::Registry::new(
            seq_id::SqliteStore::memory().unwrap(),
        ))
    }

    fn boot_on(reg: seq_id::Registry<seq_id::SqliteStore>) -> (u16, SentMail) {
        let mail = SentMail::default();
        let app = seq_idd::App {
            reg,
            mailer: Box::new(mail.clone()),
            claims: None,
            github: None,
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
    pub(crate) struct TcpId(pub(crate) u16);
    impl IdHttp for TcpId {
        fn call(
            &self,
            method: &str,
            url: &str,
            token: Option<&str>,
            body: Option<&serde_json::Value>,
        ) -> Result<(u16, String), String> {
            let at = url.find("/v1").or_else(|| url.find("/health"));
            let path = &url[at.ok_or("not a registry URL")?..];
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

    /// `TcpId` that counts the calls that reach the registry.
    struct Counted(TcpId, std::sync::atomic::AtomicUsize);
    impl IdHttp for Counted {
        fn call(
            &self,
            method: &str,
            url: &str,
            token: Option<&str>,
            body: Option<&serde_json::Value>,
        ) -> Result<(u16, String), String> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.0.call(method, url, token, body)
        }
    }

    pub(crate) fn code(mail: &SentMail) -> String {
        mail.0.lock().unwrap().last().unwrap().1.clone()
    }

    /// A peers `Machine` on `kv` (so its machine key is the account's too), offline, consented — what the
    /// app hands `account_*` calls through `live.peers`.
    pub(crate) fn peer_machine(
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

        // The new computer shows its 96-bit code; the trusted one must be given that code, as typed from the
        // new computer's screen, before it asks the registry for anything.
        let shown = k2.fingerprint();
        assert_eq!(shown.len(), 29);
        let counted = Counted(TcpId(port), Default::default());
        let other = s.machines[0].key.fingerprint();
        let flipped = match shown.as_bytes()[0] {
            b'0' => format!("1{}", &shown[1..]),
            _ => format!("0{}", &shown[1..]),
        };
        for typed in [other, shown[..24].to_string(), String::new(), flipped] {
            let why = admit(
                &store,
                &sec1,
                &kv1,
                &counted,
                &ev,
                Some(&peers1),
                &key2,
                &typed,
            )
            .unwrap_err();
            assert!(why.contains("code"), "{why}");
        }
        assert_eq!(
            counted.1.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "a wrong code reached the registry"
        );
        assert!(admit(
            &store,
            &sec2,
            &kv2,
            &http,
            &ev,
            Some(&peers2),
            &key2,
            &shown
        )
        .is_err());
        assert!(peers2.with(|m| Ok(m.circle_keys().is_empty())).unwrap());
        // The trusted computer admits it: the registry goes active and the circle the admit carries links
        // the new machine on this side too. Case and spacing of the typed code do not matter.
        let typed = shown.replace(' ', "").to_uppercase();
        let s1 = admit(
            &store,
            &sec1,
            &kv1,
            &http,
            &ev,
            Some(&peers1),
            &key2,
            &typed,
        )
        .unwrap();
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
        struct WrongBind(TcpId);
        impl IdHttp for WrongBind {
            fn call(
                &self,
                method: &str,
                url: &str,
                token: Option<&str>,
                body: Option<&serde_json::Value>,
            ) -> Result<(u16, String), String> {
                if url.ends_with("/v1/session/bind") {
                    return Ok((200, serde_json::json!({"machine":null}).to_string()));
                }
                self.0.call(method, url, token, body)
            }
        }
        let wrong = status(&store, &sec2, &kv2, &WrongBind(TcpId(port)), Some(&peers2)).unwrap();
        assert!(!wrong.bound);
        assert!(peers2.with(|m| Ok(m.circle_keys().is_empty())).unwrap());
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
        let before = peers1.with(|m| Ok(m.net_gen())).unwrap();
        let s1 = revoke(&store, &sec1, &kv1, &http, &ev, Some(&peers1), &key2).unwrap();
        assert_eq!(s1.machines[1].state, MachineState::Revoked);
        assert!(peers1.with(|m| Ok(m.net_gen())).unwrap() > before);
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

        signout(&store, &sec1, &http, &ev, Some(&peers1)).unwrap();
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

    /// A real `seq-relay` on loopback whose port stays bound across restarts (a drop, then the relay back on the same
    /// address). Dropping the runtime closes every socket it holds.
    #[cfg(feature = "peers")]
    pub(crate) struct LoopRelay(std::net::TcpListener);

    #[cfg(feature = "peers")]
    impl LoopRelay {
        pub(crate) fn new() -> LoopRelay {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.set_nonblocking(true).unwrap();
            LoopRelay(l)
        }
        pub(crate) fn addr(&self) -> std::net::SocketAddr {
            self.0.local_addr().unwrap()
        }
        pub(crate) fn up(&self) -> RelayUp {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let l = self.0.try_clone().unwrap();
            // A clone does not keep non-blocking mode on every platform (Windows): a blocking accept would hold the
            // runtime's one worker, and the relay would never answer a handshake.
            l.set_nonblocking(true).unwrap();
            rt.spawn(async move {
                let l = tokio::net::TcpListener::from_std(l).unwrap();
                seq_relay::serve(l, seq_relay::Config::default())
                    .await
                    .unwrap();
            });
            RelayUp(Some(rt))
        }
    }

    /// The relay while it runs; dropped, every socket it holds closes, without waiting on its threads.
    #[cfg(feature = "peers")]
    pub(crate) struct RelayUp(Option<tokio::runtime::Runtime>);

    #[cfg(feature = "peers")]
    impl Drop for RelayUp {
        fn drop(&mut self) {
            if let Some(rt) = self.0.take() {
                rt.shutdown_background();
            }
        }
    }

    /// A consented peers machine on the app's network stack, iroh with no relay, no discovery and no address of
    /// anyone (so no QUIC path to any other computer), with the circle's WebSocket relay beside it.
    #[cfg(feature = "peers")]
    fn isolated_machine(kv: &crate::peers::testing::MemVault, name: &str) -> Peers {
        use crate::peers::machine::{Machine as PeerMachine, NetFactory};
        use crate::peers::{iroh_net::IrohNet, net::Net, store::PeerDb, ws_net::WsNet};
        use seq_peer::iroh::{IrohOptions, Relays};
        let f: NetFactory = Box::new(|id, _| {
            let iroh = IrohNet::with_options(
                id,
                IrohOptions {
                    relays: Relays::Off,
                    bind: Some("127.0.0.1:0".parse().unwrap()),
                    lan_discovery: false,
                    dns_discovery: false,
                    ..IrohOptions::default()
                },
            )?;
            Ok(Box::new(WsNet::new(Box::new(iroh), id)) as Box<dyn Net>)
        });
        let mut m = PeerMachine::with_db(PeerDb::memory().unwrap(), kv, name, f, now_ms()).unwrap();
        m.acknowledge(now_ms()).unwrap();
        Arc::new(crate::peers::commands::PeersApp::on(m))
    }

    /// Two computers of one account on different networks: no LAN, no hole punch, no iroh relay, no address of each
    /// other. The one Nova Connect address they signed in to is the registry and, for WebSocket upgrades, the relay
    /// (here a real seq-relay where the address points; the registry calls reach seq-idd). Over it the circle's
    /// computers find each other and a sealed request gets its answer; a dropped relay heals; a revoked computer is
    /// heard no more; signing out closes the account's relay.
    #[cfg(feature = "peers")]
    #[test]
    fn computers_on_different_networks_meet_on_the_connect_servers_relay() {
        use std::time::{Duration, Instant};
        let relay = LoopRelay::new();
        let server = relay.up();
        let ws = format!("ws://{}", relay.addr());
        let (port, mail) = boot();
        let http = TcpId(port);
        let store = Store::memory_db().unwrap();
        let ev = NoEvents;
        set_url(&store, &format!("http://{}", relay.addr())).unwrap();
        let enroll = |name: &str| {
            let (sec, kv) = (
                seq_vault::MemStore::default(),
                crate::peers::testing::MemVault::default(),
            );
            let p = isolated_machine(&kv, name);
            signin_start(&store, &http, "rae@example.com").unwrap();
            let s = signin_finish(
                &store,
                &sec,
                &kv,
                &http,
                &ev,
                Some(&p),
                "rae@example.com",
                &code(&mail),
            )
            .unwrap();
            (p, s.machine.unwrap().key, sec, kv)
        };
        let (a, ka, sa, va) = enroll("Air");
        let (b, kb, sb, vb) = enroll("Studio");
        admit(
            &store,
            &sa,
            &va,
            &http,
            &ev,
            Some(&a),
            &kb.to_hex(),
            &kb.fingerprint(),
        )
        .unwrap();
        assert!(status(&store, &sb, &vb, &http, Some(&b)).unwrap().bound);
        assert!(status(&store, &sa, &va, &http, Some(&a)).unwrap().bound);
        for p in [&a, &b] {
            crate::peers::env::spawn(
                Arc::new(Mutex::new(Store::memory_db().unwrap())),
                p.clone(),
                Box::new(sequence_core::envapi::Roots::here),
            )
            .unwrap();
        }
        let view = |p: &Peers| p.with_quiet(|m| Ok(m.peers_status())).unwrap();
        // `other` is reached over the relay alone (`true`), or not at all (`false`).
        let relayed = |p: &Peers, other: KeyId, want: bool| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let s = view(p);
                let link = (s["peers"].as_array().unwrap().iter())
                    .find(|l| l["key"] == serde_json::json!(other))
                    .cloned();
                let on = link.as_ref().is_some_and(|l| l["rung"] == "websocket");
                if on == want {
                    if want {
                        assert_eq!(link.unwrap()["direct"], false, "{s}");
                        let r = (s["relay_list"].as_array().unwrap().iter())
                            .find(|r| r["url"] == ws.as_str())
                            .cloned()
                            .unwrap_or_else(|| panic!("no relay {ws} in {s}"));
                        assert_eq!(r["state"], "connected", "{s}");
                    }
                    return;
                }
                assert!(Instant::now() < end, "never {want}: {s}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let ask = |wait: u64| {
            b.env().unwrap().call(
                ka,
                "connect.info",
                serde_json::json!({}),
                Duration::from_secs(wait),
            )
        };
        relayed(&a, kb, true);
        relayed(&b, ka, true);
        // A real sealed request and its answer, carried by the relay.
        assert_eq!(ask(10).unwrap()["version"], env!("CARGO_PKG_VERSION"));

        // The relay drops: both see the link go, and it comes back on its own once the relay does.
        drop(server);
        relayed(&a, kb, false);
        let _server = relay.up();
        relayed(&a, kb, true);
        relayed(&b, ka, true);
        assert_eq!(ask(10).unwrap()["version"], env!("CARGO_PKG_VERSION"));

        // Revoked: computer 1 hears computer 2 no more, though 2 is still in the room with its old circle.
        revoke(&store, &sa, &va, &http, &ev, Some(&a), &kb.to_hex()).unwrap();
        relayed(&a, kb, false);
        assert!(ask(3).is_err(), "the revoked computer was still answered");
        assert_eq!(
            (view(&a)["relay_list"].as_array().unwrap().iter())
                .filter(|r| r["url"] == ws.as_str())
                .count(),
            1,
            "computer 1 keeps its relay for the computers still active"
        );

        // Signed out of the registry: the account's relay closes.
        switch_registry(&store, &sb, "", Some(&b)).unwrap();
        assert!(
            !(view(&b)["relay_list"].as_array().unwrap().iter()).any(|r| r["url"] == ws.as_str()),
            "{}",
            view(&b)
        );
        a.shutdown();
        b.shutdown();
    }

    /// Computer 2 as computer 1 admitted it: bound, with the circle taken, so computer 1 may use Connect on it. Its
    /// store is a file, so a second thread reads it through a connection of its own, as the app's registry reads do.
    struct Pair {
        mail: SentMail,
        _dir: tempfile::TempDir,
        db: std::path::PathBuf,
        port: u16,
        sec1: seq_vault::MemStore,
        sec2: seq_vault::MemStore,
        kv2: crate::peers::testing::MemVault,
        peers2: crate::peers::commands::Peers,
        k1: KeyId,
    }

    fn admitted_pair() -> Pair {
        let (port, mail) = boot();
        let http = TcpId(port);
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let store = Store::open(&db).unwrap();
        let ev = NoEvents;
        set_url(&store, &format!("http://127.0.0.1:{port}")).unwrap();
        let (sec1, kv1) = (
            seq_vault::MemStore::default(),
            crate::peers::testing::MemVault::default(),
        );
        let peers1 = peer_machine(&kv1, "Air");
        signin_start(&store, &http, "rae@example.com").unwrap();
        let s1 = signin_finish(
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
        let k2 = s2.machine.unwrap().key;
        admit(
            &store,
            &sec1,
            &kv1,
            &http,
            &ev,
            Some(&peers1),
            &k2.to_hex(),
            &k2.fingerprint(),
        )
        .unwrap();
        assert!(
            status(&store, &sec2, &kv2, &http, Some(&peers2))
                .unwrap()
                .bound
        );
        Pair {
            mail,
            _dir: dir,
            db,
            port,
            sec1,
            sec2,
            kv2,
            peers2,
            k1: s1.machine.unwrap().key,
        }
    }

    /// Whether computer `from` may use Connect on `on` now.
    fn connects(on: &crate::peers::commands::Peers, from: KeyId) -> bool {
        let store = Mutex::new(Store::memory_db().unwrap());
        (on.connect)
            .answer(&store, on, from, "connect.info", &serde_json::json!({}))
            .is_ok()
    }

    /// The registry's answer arrives late: the call is made, then held until released.
    struct Late {
        path: &'static str,
        refuse: bool,
        inner: TcpId,
        reached: std::sync::mpsc::Sender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }
    impl IdHttp for Late {
        fn call(
            &self,
            method: &str,
            url: &str,
            token: Option<&str>,
            body: Option<&serde_json::Value>,
        ) -> Result<(u16, String), String> {
            let answer = self.inner.call(method, url, token, body);
            if matches!(self.path, "/v1/session/bind" | "/v1/nonce") && url.ends_with("/v1/session")
            {
                // Make the old status take the bind path even though the fixture is already active.
                let (code, body) = answer?;
                let mut v: serde_json::Value = serde_json::from_str(&body).unwrap();
                v["machine"] = serde_json::Value::Null;
                return Ok((code, v.to_string()));
            }
            if url.ends_with(self.path) {
                self.reached.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
                if self.refuse {
                    return Ok((401, String::new()));
                }
            }
            answer
        }
    }

    fn delayed_status(path: &'static str, replace: bool, refuse: bool) {
        let x = admitted_pair();
        let store = Store::open(&x.db).unwrap();
        let http = TcpId(x.port);
        let peers = Some(&x.peers2);
        let (tx, reached) = std::sync::mpsc::channel();
        let (release, rx) = std::sync::mpsc::channel();
        let late = Late {
            path,
            refuse,
            inner: TcpId(x.port),
            reached: tx,
            release: Mutex::new(rx),
        };
        std::thread::scope(|scope| {
            let resume = release;
            let read = scope.spawn(|| {
                let db = Store::open_read_only(&x.db).unwrap();
                refresh_with(peers, || status(&db, &x.sec2, &x.kv2, &late, peers))
            });
            reached
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            let old = token(&x.sec2).unwrap();
            if replace {
                signin_start(&store, &http, "rae@example.com").unwrap();
                let fresh = signin_finish(
                    &store,
                    &x.sec2,
                    &x.kv2,
                    &http,
                    &NoEvents,
                    peers,
                    "rae@example.com",
                    &code(&x.mail),
                )
                .unwrap();
                assert!(fresh.signed_in && fresh.bound);
            }
            let current = token(&x.sec2).unwrap();
            resume.send(()).unwrap();
            let result = read.join().unwrap();
            if replace {
                assert!(current != old);
                assert!(
                    token(&x.sec2).unwrap() == current,
                    "{path} deleted the replacement"
                );
                assert!(watching(&x.peers2) && connects(&x.peers2, x.k1));
                assert!(
                    result.is_err(),
                    "the monitor must not publish a stale status"
                );
                let next = status(&store, &x.sec2, &x.kv2, &http, peers).unwrap();
                assert!(next.signed_in && next.bound);
            } else {
                let s = result.unwrap();
                assert!(!s.signed_in && !s.bound);
                assert!(!has_session(&x.sec2));
                assert!(!watching(&x.peers2) && !connects(&x.peers2, x.k1));
            }
        });
    }

    enum StartupRead {
        Refresh,
        Enrollment,
    }

    fn delayed_before_peer_start(read: StartupRead, path: &'static str, refuse: bool) {
        let x = admitted_pair();
        let slot = std::sync::OnceLock::<Peers>::new();
        let (tx, reached) = std::sync::mpsc::channel();
        let (release, rx) = std::sync::mpsc::channel();
        let late = Late {
            path,
            refuse,
            inner: TcpId(x.port),
            reached: tx,
            release: Mutex::new(rx),
        };
        let refresh = |http: &dyn IdHttp| {
            refresh_with(slot.get(), || {
                let db = Store::open_read_only(&x.db).unwrap();
                status_with(&db, &x.sec2, &x.kv2, http, || slot.get())
            })
        };
        std::thread::scope(|scope| {
            let resume = release;
            let read = scope.spawn(|| match read {
                StartupRead::Refresh => refresh(&late),
                StartupRead::Enrollment => {
                    let db = Store::open_read_only(&x.db).unwrap();
                    let server = base(&db).unwrap();
                    let http = TcpId(x.port);
                    let mut login = Challenge::default();
                    login
                        .start(
                            &http,
                            &server,
                            "email",
                            Some("rae@example.com"),
                            seq_id::now(),
                        )
                        .unwrap();
                    let reply = login
                        .poll(&http, &server, Some(&code(&x.mail)), seq_id::now())
                        .unwrap();
                    // Only delay the status after saving, never the machines read during preparation.
                    let prepared = prepare_enrollment(server, &x.kv2, &http, reply).unwrap();
                    commit_enrollment(
                        &db,
                        &x.sec2,
                        &x.kv2,
                        &late,
                        &NoEvents,
                        || slot.get(),
                        prepared,
                    )
                }
            });
            reached
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            // Bridge ready starts peers on the first bound answer and refreshes again.
            let http = TcpId(x.port);
            let original = token(&x.sec2).unwrap();
            assert!(refresh(&http).unwrap().bound);
            let peers = slot.get_or_init(|| peer_machine(&x.kv2, "Mini"));
            assert!(refresh(&http).unwrap().bound);
            assert!(token(&x.sec2).unwrap() == original);
            assert!(watching(peers) && connects(peers, x.k1));
            resume.send(()).unwrap();
            let result = read.join().unwrap();
            if refuse {
                let s = result.unwrap();
                assert!(!s.signed_in && !s.bound);
                assert!(!has_session(&x.sec2));
                assert!(!connects(peers, x.k1), "{path} left the sponsor admitted");
                assert!(!watching(peers));
            } else {
                assert!(matches!(result, Err(why) if why == ACCOUNT_CHANGED));
                assert!(token(&x.sec2).unwrap() == original);
                assert!(watching(peers) && connects(peers, x.k1));
            }
        });
    }

    #[test]
    fn current_401_before_peer_start_ends_admission() {
        for path in ["/v1/session", "/v1/machines"] {
            delayed_before_peer_start(StartupRead::Refresh, path, true);
        }
    }

    #[test]
    fn stale_success_before_peer_start_cannot_publish() {
        delayed_before_peer_start(StartupRead::Refresh, "/v1/machines", false);
    }

    #[test]
    fn enrollment_401_before_peer_start_ends_admission() {
        for path in ["/v1/session", "/v1/machines"] {
            delayed_before_peer_start(StartupRead::Enrollment, path, true);
        }
    }

    #[test]
    fn enrollment_success_before_peer_start_cannot_publish() {
        delayed_before_peer_start(StartupRead::Enrollment, "/v1/machines", false);
    }

    #[test]
    fn stale_session_401_preserves_the_new_login() {
        delayed_status("/v1/session", true, true);
    }

    #[test]
    fn stale_machines_401_preserves_the_new_login() {
        delayed_status("/v1/machines", true, true);
    }

    #[test]
    fn stale_bind_401_preserves_the_new_login() {
        delayed_status("/v1/session/bind", true, true);
    }

    #[test]
    fn stale_bind_nonce_401_preserves_the_new_login() {
        delayed_status("/v1/nonce", true, true);
    }

    #[test]
    fn stale_success_cannot_publish_the_old_session() {
        delayed_status("/v1/machines", true, false);
    }

    #[test]
    fn current_401_ends_the_session_and_admission() {
        for path in [
            "/v1/session",
            "/v1/machines",
            "/v1/session/bind",
            "/v1/nonce",
        ] {
            delayed_status(path, false, true);
        }
    }

    /// A later computer the person's GitHub account (or a typed pairing code) already linked to this one waits in the
    /// account: that link proved its key, so one Allow admits it with no code typed. A waiting computer this one has
    /// not linked is refused before the registry is asked; it still needs its code or Add a device.
    #[test]
    fn a_waiting_computer_already_linked_here_is_allowed_with_one_click_and_no_other_is() {
        let (port, mail) = boot();
        let http = TcpId(port);
        let store = Store::memory_db().unwrap();
        let ev = NoEvents;
        set_url(&store, &format!("http://127.0.0.1:{port}")).unwrap();
        let sign_in = |sec: &seq_vault::MemStore,
                       kv: &crate::peers::testing::MemVault,
                       peers: &crate::peers::commands::Peers| {
            signin_start(&store, &http, "rae@example.com").unwrap();
            signin_finish(
                &store,
                sec,
                kv,
                &http,
                &ev,
                Some(peers),
                "rae@example.com",
                &code(&mail),
            )
            .unwrap()
        };
        let (sec1, kv1) = (
            seq_vault::MemStore::default(),
            crate::peers::testing::MemVault::default(),
        );
        let peers1 = peer_machine(&kv1, "Air");
        assert!(sign_in(&sec1, &kv1, &peers1).bound);
        let (sec2, kv2) = (
            seq_vault::MemStore::default(),
            crate::peers::testing::MemVault::default(),
        );
        let peers2 = peer_machine(&kv2, "Mini");
        let k2 = sign_in(&sec2, &kv2, &peers2).machine.unwrap().key;
        let (sec3, kv3) = (
            seq_vault::MemStore::default(),
            crate::peers::testing::MemVault::default(),
        );
        let peers3 = peer_machine(&kv3, "Studio");
        let k3 = sign_in(&sec3, &kv3, &peers3).machine.unwrap().key;

        // Not linked here: refused, and the registry is never asked.
        let counted = Counted(TcpId(port), Default::default());
        let why = allow_linked(
            &store,
            &sec1,
            &kv1,
            &counted,
            &ev,
            Some(&peers1),
            &k3.to_hex(),
        )
        .unwrap_err();
        assert!(why.contains("code"), "{why}");
        assert_eq!(counted.1.load(std::sync::atomic::Ordering::SeqCst), 0);
        // Without peers this computer cannot tell what it links: refused too.
        assert!(allow_linked(&store, &sec1, &kv1, &counted, &ev, None, &k2.to_hex()).is_err());

        // Temporary SSH access proves neither ownership nor membership in the device circle.
        peers1
            .with(|m| {
                assert!(m.social.admit_device(
                    seq_peer::social::DeviceLink {
                        key: k3,
                        name: "Studio".into(),
                        since: now_ms(),
                        host: false,
                        kind: seq_peer::social::DeviceKind::Remote,
                        expires_at: None,
                    },
                    "Air",
                    now_ms(),
                ));
                assert!(m.is_linked(&k3.to_hex()));
                Ok(())
            })
            .unwrap();
        let before = status(&store, &sec1, &kv1, &http, Some(&peers1)).unwrap();
        let remote = before
            .devices
            .iter()
            .find(|d| d.key == k3.to_hex())
            .unwrap();
        assert!(!remote.linked, "no one-click Allow on the pending SSH row");
        assert!(allow_linked(
            &store,
            &sec1,
            &kv1,
            &counted,
            &ev,
            Some(&peers1),
            &k3.to_hex()
        )
        .is_err());
        assert_eq!(counted.1.load(std::sync::atomic::Ordering::SeqCst), 0);

        // Linked here first (as the GitHub account links the person's computers), then one Allow admits it.
        peers1
            .with(|m| m.account_admit_computer(k2, "Mini", now_ms()).map(|_| ()))
            .unwrap();
        let s = allow_linked(&store, &sec1, &kv1, &http, &ev, Some(&peers1), &k2.to_hex()).unwrap();
        let row = |k: KeyId| s.machines.iter().find(|m| m.key == k).unwrap().state;
        assert_eq!(row(k2), MachineState::Active);
        assert_eq!(row(k3), MachineState::Pending, "only the linked one");
        // The joining computer's own Allow is never one: it is not active in the account.
        assert!(
            allow_linked(&store, &sec3, &kv3, &http, &ev, Some(&peers3), &k3.to_hex()).is_err()
        );
    }

    #[test]
    fn a_late_status_after_sign_out_or_a_registry_change_admits_nobody() {
        for change in ["sign out", "registry change"] {
            let x = admitted_pair();
            assert!(
                connects(&x.peers2, x.k1),
                "a fresh sign-in admits the sponsor"
            );
            let (reached_tx, reached) = std::sync::mpsc::channel();
            let (release, release_rx) = std::sync::mpsc::channel();
            let late = Late {
                path: "/v1/machines",
                refuse: false,
                inner: TcpId(x.port),
                reached: reached_tx,
                release: Mutex::new(release_rx),
            };
            std::thread::scope(|scope| {
                let read = scope.spawn(|| {
                    let store = Store::open_read_only(&x.db).unwrap();
                    status(&store, &x.sec2, &x.kv2, &late, Some(&x.peers2)).map(|s| s.bound)
                });
                reached.recv().unwrap();
                let store = Store::open(&x.db).unwrap();
                match change {
                    "sign out" => {
                        signout(&store, &x.sec2, &TcpId(x.port), &NoEvents, Some(&x.peers2))
                            .unwrap()
                    }
                    _ => switch_registry(&store, &x.sec2, "https://other.example", Some(&x.peers2))
                        .unwrap(),
                }
                assert!(
                    !connects(&x.peers2, x.k1),
                    "{change} ends admission at once"
                );
                release.send(()).unwrap();
                assert!(
                    read.join().unwrap().is_err(),
                    "{change}: the late read reports no account"
                );
            });
            assert!(
                !connects(&x.peers2, x.k1),
                "{change}: the late answer admitted the sponsor again"
            );
        }
    }

    #[test]
    fn a_credential_store_that_cannot_be_read_ends_admission() {
        struct Broken;
        impl seq_vault::Store for Broken {
            fn get(&self, _: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
                Err(seq_vault::VaultError::Locked("locked".into()))
            }
            fn put(&self, _: &seq_vault::Name, _: &[u8]) -> Result<(), seq_vault::VaultError> {
                Err(seq_vault::VaultError::Locked("locked".into()))
            }
            fn delete(&self, _: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
                Err(seq_vault::VaultError::Locked("locked".into()))
            }
        }
        let x = admitted_pair();
        let store = Store::open(&x.db).unwrap();
        let http = TcpId(x.port);
        assert!(connects(&x.peers2, x.k1));
        assert!(status(&store, &Broken, &x.kv2, &http, Some(&x.peers2)).is_err());
        assert!(
            !connects(&x.peers2, x.k1),
            "a session that cannot be read admits nobody"
        );
        // The session itself was never lost: once the store reads again, so does admission.
        assert!(
            status(&store, &x.sec2, &x.kv2, &http, Some(&x.peers2))
                .unwrap()
                .bound
        );
        assert!(connects(&x.peers2, x.k1));
    }

    /// "Update all online machines": an admitted computer may ask this one to update to a release, which this
    /// computer's own updater then checks and installs. The ask carries a version and nothing else; anything but a
    /// release version is refused, and a computer that is not admitted cannot ask at all.
    #[test]
    fn project_history_is_local_even_for_an_admitted_computer() {
        let pair = admitted_pair();
        assert!(connects(&pair.peers2, pair.k1));
        let store = Mutex::new(Store::memory_db().unwrap());
        for op in [
            "history.list",
            "history.import",
            "history.batches",
            "history.undo",
        ] {
            let answer = pair.peers2.connect.answer(
                &store,
                &pair.peers2,
                pair.k1,
                op,
                &serde_json::json!({}),
            );
            assert_eq!(
                answer.unwrap_err(),
                "Project history is local to this computer"
            );
        }
    }

    #[test]
    fn an_admitted_computer_can_ask_for_an_update_and_reads_this_ones_version() {
        let x = admitted_pair();
        let store = Mutex::new(Store::memory_db().unwrap());
        let ask = |from: KeyId, version: &str| {
            (x.peers2.connect).answer(
                &store,
                &x.peers2,
                from,
                "connect.update",
                &serde_json::json!({ "version": version }),
            )
        };
        let info = (x.peers2.connect)
            .answer(
                &store,
                &x.peers2,
                x.k1,
                "connect.info",
                &serde_json::json!({}),
            )
            .unwrap();
        assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(x.peers2.connect.take_update(), None);
        for bad in [
            "",
            "latest",
            "0.3",
            "0.3.3-rc.1",
            "../0.3.3",
            "v0.3.3; rm -rf /",
        ] {
            assert!(ask(x.k1, bad).is_err(), "{bad:?} is not a release version");
        }
        assert_eq!(x.peers2.connect.take_update(), None);
        assert!(
            ask(KeyId([7; 32]), "0.3.3").is_err(),
            "only an admitted computer asks"
        );
        assert_eq!(x.peers2.connect.take_update(), None);
        assert_eq!(ask(x.k1, "v0.3.3").unwrap()["queued"], true);
        assert_eq!(x.peers2.connect.take_update().as_deref(), Some("0.3.3"));
        assert_eq!(
            x.peers2.connect.take_update(),
            None,
            "an ask is handed on once"
        );
    }

    /// A first computer wiped before it admitted itself: its registration was never renewed, so the next computer
    /// to sign in becomes first and joins at once. While that registration is fresh, the next one waits instead,
    /// and its sign-in still succeeds.
    #[test]
    fn a_first_computer_lost_while_pending_does_not_stop_the_next_one_joining() {
        for (age, joins) in [(seq_id::FIRST_CLAIM_MS + 60_000, true), (0, false)] {
            use seq_id::Store as _;
            let reg = seq_id::Registry::new(seq_id::SqliteStore::memory().unwrap());
            let person = seq_id::Person {
                id: "p-rae".into(),
                email: "rae@example.com".into(),
                created_at: 1,
            };
            reg.store.put_person(&person).unwrap();
            let lost = seq_peer::id::Identity::generate().unwrap();
            let at = seq_id::now() - age;
            reg.store
                .put_machine(&seq_id::Machine {
                    key: lost.key(),
                    person_id: person.id.clone(),
                    name: "Wiped".into(),
                    state: MachineState::Pending,
                    attested_at: at,
                    added_at: at,
                    circle: None,
                    relay_hint: 0,
                })
                .unwrap();
            let (port, mail) = boot_on(reg);
            let http = TcpId(port);
            let store = Store::memory_db().unwrap();
            set_url(&store, &format!("http://127.0.0.1:{port}")).unwrap();
            signin_start(&store, &http, "rae@example.com").unwrap();
            let (sec, kv) = (
                seq_vault::MemStore::default(),
                crate::peers::testing::MemVault::default(),
            );
            let s = signin_finish(
                &store,
                &sec,
                &kv,
                &http,
                &NoEvents,
                None,
                "rae@example.com",
                &code(&mail),
            )
            .unwrap();
            let state = s.machine.unwrap().state;
            assert_eq!(
                (state == MachineState::Active, s.bound),
                (joins, joins),
                "lost {age} ms ago"
            );
        }
    }

    #[test]
    fn github_poll_keeps_the_device_grant_private_and_honours_backoff() {
        struct Fake;
        impl IdHttp for Fake {
            fn call(
                &self,
                _: &str,
                url: &str,
                _: Option<&str>,
                body: Option<&serde_json::Value>,
            ) -> R<(u16, String)> {
                if url.ends_with("/device") {
                    return Ok((200,serde_json::json!({"verification_uri":"https://github.com/login/device","device_code":"private","user_code":"ABCD-EFGH","interval":5,"expires_in":900}).to_string()));
                }
                assert_eq!(body.unwrap()["device_code"], "private");
                Ok((
                    200,
                    serde_json::json!({"pending":true,"interval":10}).to_string(),
                ))
            }
        }
        let mut login = Challenge::default();
        let v = login
            .start(&Fake, "https://id.example.com", "github", None, 0)
            .unwrap();
        assert!(!v.to_string().contains("private"));
        assert_eq!(
            login
                .poll(&Fake, "https://id.example.com", None, 0)
                .unwrap()["interval"],
            5
        );
        assert_eq!(
            login
                .poll(&Fake, "https://id.example.com", None, 5000)
                .unwrap()["interval"],
            10
        );
        assert!(login
            .poll(&Fake, "https://elsewhere.example.com", None, 15000)
            .is_err());
        assert!(login
            .poll(&Fake, "https://id.example.com", None, 900000)
            .is_err());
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

    /// A mistyped account server is removed with "" (Settings' Clear): the setting is gone, the session read from it
    /// admits nobody, and the background check stops with it.
    #[test]
    fn an_empty_account_server_clears_the_setting_and_ends_admission() {
        if std::env::var_os("SEQUENCE_ID_URL").is_some() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let (hub, _) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = Api {
            store: Arc::new(Mutex::new(
                Store::open(dir.path().join("store.db")).unwrap(),
            )),
            trace_db_path: None,
            hub,
            socket: dir.path().join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(NoEvents),
            live: Default::default(),
        };
        api.account_set_url("https://github.com/naidx0").unwrap();
        assert_eq!(api.account_url().unwrap()["from"], "setting");
        api.account_set_url("").unwrap();
        assert_eq!(
            api.account_url().unwrap(),
            serde_json::json!({"url": null, "from": "none"})
        );
        // On a signed-in, admitted computer: clearing ends admission at once and the rounds stop.
        let x = admitted_pair();
        let store = Store::open(&x.db).unwrap();
        assert!(watching(&x.peers2) && connects(&x.peers2, x.k1));
        switch_registry(&store, &x.sec2, " ", Some(&x.peers2)).unwrap();
        assert_eq!(id_url(&store), None);
        assert!(!connects(&x.peers2, x.k1), "a cleared server admits nobody");
        assert!(tick(&store, &x.sec2, &x.kv2, &Unasked, &x.peers2).is_none());
        let s = status(&store, &x.sec2, &x.kv2, &Unasked, Some(&x.peers2)).unwrap();
        assert!(!s.signed_in && s.url.is_none());
    }

    /// A registry call waits on the network for up to 15 s per request, so none may hold the chat writer meanwhile.
    #[test]
    fn registry_calls_never_wait_on_the_chat_writer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store.db");
        let (hub, _) =
            sequence_core::approval::ApprovalHub::new(sequence_core::approval::Mode::Ask);
        let api = Arc::new(Api {
            store: Arc::new(Mutex::new(Store::open(&path).unwrap())),
            trace_db_path: Some(path),
            hub,
            socket: dir.path().join("approvals.sock"),
            runs: Arc::default(),
            events: Arc::new(NoEvents),
            live: Default::default(),
        });
        let writer = api.store.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let a = api.clone();
        let key = "ab".repeat(32);
        std::thread::spawn(move || {
            let _ = tx.send([
                a.account_status().is_ok(),
                a.account_signin_start("rae@example.com").is_err(),
                a.account_signin_finish("rae@example.com", "123456")
                    .is_err(),
                a.account_admit(&key, "code").is_err(),
                a.account_revoke(&key).is_err(),
                a.account_signout().is_ok(),
            ]);
        });
        let answered = rx.recv_timeout(std::time::Duration::from_secs(10));
        drop(writer);
        assert_eq!(
            answered,
            Ok([true; 6]),
            "a registry call waited on the chat writer"
        );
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

    /// A session token belongs to the account server that issued it: another address, or none, deletes it before the
    /// address is saved, so no read ever sends it to the new server. The same address saved again keeps it, and a store
    /// that will not delete it keeps the old address too.
    #[test]
    fn another_account_server_never_gets_the_old_ones_session_token() {
        struct Refuses(seq_vault::MemStore, fn() -> seq_vault::VaultError);
        impl seq_vault::Store for Refuses {
            fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
                self.0.get(n)
            }
            fn put(&self, n: &seq_vault::Name, v: &[u8]) -> Result<(), seq_vault::VaultError> {
                self.0.put(n, v)
            }
            fn delete(&self, _: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
                Err((self.1)())
            }
        }
        let store = Store::memory_db().unwrap();
        let setting = || store.kv(URL_KEY).unwrap().unwrap_or_default();
        let secrets = seq_vault::MemStore::default();
        let token = "ab".repeat(32);
        switch_registry(&store, &secrets, "https://id.one.example", None).unwrap();
        save_token(&secrets, &token).unwrap();
        switch_registry(&store, &secrets, " https://id.one.example/ ", None).unwrap();
        assert!(has_session(&secrets), "the same server keeps its session");
        switch_registry(&store, &secrets, "http://id.two.example", None).unwrap_err();
        assert!(has_session(&secrets), "a refused address changes nothing");
        switch_registry(&store, &secrets, "https://id.two.example", None).unwrap();
        assert_eq!(setting(), "https://id.two.example");
        assert!(
            !has_session(&secrets),
            "the old server's token is still here for the new one"
        );
        // So the next read has nothing to send: it never asks the new server anything.
        let keys = crate::peers::testing::MemVault::default();
        assert!(
            !status(&store, &secrets, &keys, &Unasked, None)
                .unwrap()
                .signed_in
        );
        save_token(&secrets, &token).unwrap();
        switch_registry(&store, &secrets, "", None).unwrap();
        assert!(!has_session(&secrets), "a cleared server keeps no session");

        // A store that refuses the delete: the token is never paired with the new address.
        let locked = Refuses(Default::default(), || {
            seq_vault::VaultError::Locked("locked".into())
        });
        set_url(&store, "https://id.one.example").unwrap();
        save_token(&locked.0, &token).unwrap();
        switch_registry(&store, &locked, "https://id.two.example", None).unwrap_err();
        assert_eq!(setting(), "https://id.one.example");
        assert!(has_session(&locked.0));
        // No credential store at all holds no token, so the address still changes.
        let none = Refuses(Default::default(), || {
            seq_vault::VaultError::NoStore("none".into())
        });
        switch_registry(&store, &none, "https://id.two.example", None).unwrap();
        assert_eq!(setting(), "https://id.two.example");
    }

    /// A credential store that counts its reads: on a Mac each read of a kept item the app may not open is a
    /// password prompt, so a timer that reads it is a prompt every round. `refuse` answers every read as the person
    /// clicking Deny.
    #[derive(Default)]
    struct Reads {
        inner: seq_vault::MemStore,
        refuse: bool,
        n: std::sync::atomic::AtomicUsize,
    }
    impl seq_vault::Store for Reads {
        fn get(&self, n: &seq_vault::Name) -> Result<Option<Vec<u8>>, seq_vault::VaultError> {
            self.n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if self.refuse {
                return Err(seq_vault::VaultError::Denied("denied".into()));
            }
            self.inner.get(n)
        }
        fn put(&self, n: &seq_vault::Name, v: &[u8]) -> Result<(), seq_vault::VaultError> {
            self.inner.put(n, v)
        }
        fn delete(&self, n: &seq_vault::Name) -> Result<(), seq_vault::VaultError> {
            self.inner.delete(n)
        }
    }
    impl Reads {
        fn reads(&self) -> usize {
            self.n.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    /// An account server no test should reach.
    struct Unasked;
    impl IdHttp for Unasked {
        fn call(
            &self,
            _: &str,
            url: &str,
            _: Option<&str>,
            _: Option<&serde_json::Value>,
        ) -> Result<(u16, String), String> {
            panic!("asked the account server: {url}")
        }
    }

    /// [`watch`] on a test's own stores: what one background round reads.
    fn tick(
        store: &Store,
        secrets: &dyn seq_vault::Store,
        keys: &dyn KeyVault,
        http: &dyn IdHttp,
        peers: &crate::peers::commands::Peers,
    ) -> Option<R<AccountStatus>> {
        watching(peers).then(|| status(store, secrets, keys, http, Some(peers)))
    }

    /// With no account server set, Connect has nothing to check: neither a round of the background check nor a read
    /// the person makes opens the credential store, even with a session kept there from before.
    #[test]
    fn with_no_account_server_the_background_check_never_reads_the_credential_store() {
        if std::env::var_os("SEQUENCE_ID_URL").is_some() {
            return;
        }
        let store = Store::memory_db().unwrap();
        let kv = crate::peers::testing::MemVault::default();
        let peers = peer_machine(&kv, "Air");
        let secrets = Reads::default();
        save_token(&secrets.inner, &"ab".repeat(32)).unwrap();
        for _ in 0..5 {
            assert!(tick(&store, &secrets, &kv, &Unasked, &peers).is_none());
        }
        assert!(
            !status(&store, &secrets, &kv, &Unasked, Some(&peers))
                .unwrap()
                .signed_in
        );
        for _ in 0..5 {
            assert!(tick(&store, &secrets, &kv, &Unasked, &peers).is_none());
        }
        // Nor does the launch's check for a session to bind.
        assert!(!signed_in_with(&store, &secrets));
        assert_eq!(
            secrets.reads(),
            0,
            "no account server, no credential store read"
        );
        // Control: with a server named, the same kept session is read and found.
        set_url(&store, "https://id.example.com").unwrap();
        assert!(signed_in_with(&store, &secrets));
        assert_eq!(secrets.reads(), 1);
    }

    /// Signed out, or refused by the credential store: the read that found it is the last until the person acts.
    /// Rounds of the background check read nothing more, and a sign-in starts them again.
    #[test]
    fn signed_out_or_refused_the_background_check_stops_reading_the_credential_store() {
        let (port, mail) = boot();
        let http = TcpId(port);
        let store = Store::memory_db().unwrap();
        set_url(&store, &format!("http://127.0.0.1:{port}")).unwrap();
        let kv = crate::peers::testing::MemVault::default();
        let peers = peer_machine(&kv, "Air");
        // Signed out: the person opens Connect once; nothing is kept, and no round reads again.
        let secrets = Reads::default();
        assert!(
            !status(&store, &secrets, &kv, &http, Some(&peers))
                .unwrap()
                .signed_in
        );
        for _ in 0..5 {
            assert!(tick(&store, &secrets, &kv, &http, &peers).is_none());
        }
        assert_eq!(secrets.reads(), 1, "signed out: one read, the person's");
        // A sign-in the person makes starts the rounds again.
        signin_start(&store, &http, "rae@example.com").unwrap();
        let ev = NoEvents;
        signin_finish(
            &store,
            &secrets,
            &kv,
            &http,
            &ev,
            Some(&peers),
            "rae@example.com",
            &code(&mail),
        )
        .unwrap();
        assert!(
            tick(&store, &secrets, &kv, &http, &peers)
                .unwrap()
                .unwrap()
                .signed_in
        );
        // The store then refuses (the person clicked Deny): one refused read, and no round asks again.
        let refused = Reads {
            refuse: true,
            ..Reads::default()
        };
        assert!(tick(&store, &refused, &kv, &http, &peers).unwrap().is_err());
        for _ in 0..5 {
            assert!(tick(&store, &refused, &kv, &http, &peers).is_none());
        }
        assert_eq!(refused.reads(), 1, "refused: no prompt after the first");
        // Reading the account again on purpose, with the store answering, starts the rounds once more.
        assert!(
            status(&store, &secrets, &kv, &http, Some(&peers))
                .unwrap()
                .signed_in
        );
        assert!(tick(&store, &secrets, &kv, &http, &peers).is_some());
    }

    /// A live session is still watched, and its end is still fail-closed: once the session is signed out
    /// everywhere, the next round admits nobody and the rounds stop until a sign-in.
    #[test]
    fn a_watched_session_that_ends_clears_admission_and_stops_the_rounds() {
        let x = admitted_pair();
        let store = Store::open(&x.db).unwrap();
        let http = TcpId(x.port);
        let s = tick(&store, &x.sec2, &x.kv2, &http, &x.peers2)
            .expect("a live session is watched")
            .unwrap();
        assert!(s.bound);
        assert!(connects(&x.peers2, x.k1));
        // "Sign out everywhere" on the other computer ends this computer's session on the server.
        signout(&store, &x.sec1, &http, &NoEvents, None).unwrap();
        let s = tick(&store, &x.sec2, &x.kv2, &http, &x.peers2)
            .expect("the round that finds the session ended")
            .unwrap();
        assert!(!s.signed_in && !s.bound);
        assert!(!connects(&x.peers2, x.k1), "an ended session admits nobody");
        assert!(tick(&store, &x.sec2, &x.kv2, &Unasked, &x.peers2).is_none());
    }

    /// A status read on its own (sign-in, admit, revoke) that finds the session or the account server gone ends
    /// admission itself: nobody stays admitted until a later refresh happens to run.
    #[test]
    fn a_status_read_that_finds_no_session_or_no_server_ends_admission() {
        if std::env::var_os("SEQUENCE_ID_URL").is_some() {
            return;
        }
        for gone in ["session", "server"] {
            let x = admitted_pair();
            let store = Store::open(&x.db).unwrap();
            assert!(connects(&x.peers2, x.k1));
            match gone {
                "session" => drop_token(&x.sec2),
                _ => store.set_kv(URL_KEY, "").unwrap(),
            }
            let s = status(&store, &x.sec2, &x.kv2, &Unasked, Some(&x.peers2)).unwrap();
            assert!(!s.signed_in);
            assert!(
                !connects(&x.peers2, x.k1),
                "{gone} gone: nobody stays admitted"
            );
            assert!(!watching(&x.peers2), "{gone} gone: nothing left to watch");
        }
    }

    /// Only a successful health response without auth is a legacy server.
    #[test]
    fn the_sign_ins_offered_are_the_ones_the_registry_names() {
        let (port, _) = boot();
        let local = Store::memory_db().unwrap();
        set_url(&local, &format!("http://127.0.0.1:{port}/")).unwrap();
        assert_eq!(
            auth_methods(&local, &TcpId(port)),
            Ok(AuthMethods::Named(vec!["email".to_string()]))
        );
        struct Says(Result<(u16, &'static str), &'static str>);
        impl IdHttp for Says {
            fn call(
                &self,
                method: &str,
                url: &str,
                token: Option<&str>,
                body: Option<&serde_json::Value>,
            ) -> Result<(u16, String), String> {
                assert_eq!((method, url), ("GET", "https://id.example/health"));
                assert!(token.is_none() && body.is_none(), "no session is sent");
                self.0
                    .map(|(c, b)| (c, b.to_string()))
                    .map_err(String::from)
            }
        }
        let store = Store::memory_db().unwrap();
        set_url(&store, "https://id.example").unwrap();
        let says = |r| auth_methods(&store, &Says(r)).map(|m| serde_json::to_value(m).unwrap());
        assert_eq!(
            says(Ok((200, r#"{"ok":true,"auth":["github","sms",3]}"#))),
            Ok(serde_json::json!(["github"])),
            "only the sign-ins the app knows"
        );
        assert_eq!(
            says(Ok((200, r#"{"ok":true,"auth":[]}"#))),
            Ok(serde_json::json!([]))
        );
        assert_eq!(
            says(Ok((200, r#"{"ok":true,"service":"nova-connect"}"#))),
            Ok(serde_json::Value::Null),
            "a Worker from before auth"
        );
        for reply in [
            Ok((404, r#"{"error":"no such call"}"#)),
            Ok((401, "")),
            Ok((200, "not JSON")),
            Ok((200, r#"{"ok":false}"#)),
            Ok((200, "{}")),
            Ok((200, r#"{"service":"nova-connect"}"#)),
            Ok((200, r#"{"ok":true,"service":"other"}"#)),
            Ok((200, r#"{"ok":true,"service":"other","auth":["github"]}"#)),
            Ok((200, r#"{"auth":null}"#)),
            Err("the account server did not answer"),
        ] {
            assert!(says(reply).is_err(), "{reply:?}");
        }
        let unset = Store::memory_db().unwrap();
        assert_eq!(
            serde_json::to_value(auth_methods(&unset, &Says(Err("asked"))).unwrap()).unwrap(),
            "unset"
        );
    }

    /// A computer that starts offline with a kept session watches it from the first read, admitting nobody, and is
    /// admitted again by the first round after the account server answers.
    #[test]
    fn a_session_read_offline_is_watched_and_admits_again_once_the_server_answers() {
        struct Down;
        impl IdHttp for Down {
            fn call(
                &self,
                _: &str,
                _: &str,
                _: Option<&str>,
                _: Option<&serde_json::Value>,
            ) -> Result<(u16, String), String> {
                Err("could not reach the account server".into())
            }
        }
        let x = admitted_pair();
        let store = Store::open(&x.db).unwrap();
        // A fresh launch: a new peer runtime on the same machine key, nothing watched yet.
        let launched = peer_machine(&x.kv2, "Mini");
        assert!(!watching(&launched));
        assert!(status(&store, &x.sec2, &x.kv2, &Down, Some(&launched)).is_err());
        assert!(
            watching(&launched),
            "a readable session is watched through an outage"
        );
        assert!(!connects(&launched, x.k1), "unconfirmed, it admits nobody");
        let s = tick(&store, &x.sec2, &x.kv2, &TcpId(x.port), &launched)
            .expect("the next round reads again")
            .unwrap();
        assert!(s.bound);
        assert!(connects(&launched, x.k1));
    }

    /// The machine key refused by the credential store is an error, not "no key": it ends admission and the
    /// rounds, so neither the background check nor the window's wait for admission asks for the password again.
    #[test]
    fn a_refused_machine_key_ends_admission_and_the_rounds() {
        #[derive(Default)]
        struct Refusing(std::sync::atomic::AtomicUsize);
        impl KeyVault for Refusing {
            fn load(&self, _: &str) -> Result<Option<[u8; 32]>, String> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Err("denied".into())
            }
            fn store(&self, _: &str, _: &[u8; 32]) -> Result<(), String> {
                Err("denied".into())
            }
        }
        let x = admitted_pair();
        let store = Store::open(&x.db).unwrap();
        let http = TcpId(x.port);
        let keys = Refusing::default();
        assert!(connects(&x.peers2, x.k1));
        assert!(status(&store, &x.sec2, &keys, &http, Some(&x.peers2)).is_err());
        assert!(
            !connects(&x.peers2, x.k1),
            "an unreadable machine key admits nobody"
        );
        for _ in 0..5 {
            assert!(tick(&store, &x.sec2, &keys, &http, &x.peers2).is_none());
        }
        assert_eq!(keys.0.load(std::sync::atomic::Ordering::SeqCst), 1);
        // Control: the key read again on purpose, the computer is admitted again.
        assert!(
            status(&store, &x.sec2, &x.kv2, &http, Some(&x.peers2))
                .unwrap()
                .bound
        );
        assert!(connects(&x.peers2, x.k1));
    }
}
