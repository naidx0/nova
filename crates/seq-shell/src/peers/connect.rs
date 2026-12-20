//! Connect runs inside the sealed env channel. Both ends additionally require a current account admission.
use super::commands::Peers;
use super::thread_files::{confirmed_host, Host, HOST_OFFLINE};
use crate::{e, Api, R};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use seq_peer::{
    env::{transport_rung, Refusal, TransportRung},
    id::{sha256_hex, KeyId},
    tunnel::{LoopbackGuard, MAX_ACTIVE_TUNNELS, MAX_TUNNEL_CHUNK},
};
use sequence_core::{sync::Mutex, AgentEvent, Store};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream},
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_secs(300);
/// How long a preview stream waits on the browser before it asks the other computer again: `FAST` while bytes
/// move, five times longer each quiet round up to `SLOW`, so an idle stream costs about one call a second.
const FAST: Duration = Duration::from_millis(10);
const SLOW: Duration = Duration::from_secs(1);
/// How long the preview list read from the store answers a stream that asks for a port on it: a page opens several
/// streams at once, and each scan reads every thread under the chat writer. A port not on it is always read again.
const PREVIEWS_FRESH: Duration = Duration::from_secs(5);
const PART: usize = 128 * 1024;
const MAX_PARTS: usize = 64;

type DevActions = fn(&std::path::Path) -> Option<usize>;

/// The desktop supplies only a count. No command, output or process handle crosses the link.
pub fn report_dev_actions(peers: &Peers, count: DevActions) {
    let _ = peers.connect.dev_actions.set(count);
}

#[derive(Default)]
pub(crate) struct Connect {
    state: Mutex<State>,
    dev_actions: std::sync::OnceLock<DevActions>,
}

#[derive(Default)]
struct State {
    active: Vec<KeyId>,
    sockets: HashMap<(KeyId, u32), (TcpStream, Instant)>,
    listeners: HashMap<Preview, u16>,
    /// One per snapshot in flight, so a computer can hand off two threads at once.
    uploads: HashMap<(KeyId, String), (Vec<u8>, Instant)>,
    /// Preview stream round trips answered: what an idle stream costs the relay.
    io: u64,
    /// [`previews`] when it was last read.
    previews: Option<(Instant, Vec<u16>)>,
    /// The release another computer last asked this one to update to, until the app takes it.
    update: Option<String>,
    /// Where the app saves the pictures the person pastes into a prompt (`connect.pasted` reads only there).
    attachments: Option<std::path::PathBuf>,
}

impl State {
    fn retain(&mut self) {
        self.listeners
            .retain(|preview, _| self.active.contains(&preview.key));
        self.sockets
            .retain(|(k, _), (_, at)| self.active.contains(k) && at.elapsed() < IDLE);
        self.uploads
            .retain(|(k, _), (_, at)| self.active.contains(k) && at.elapsed() < IDLE);
    }
}

#[derive(Serialize, Deserialize)]
struct Thread {
    source: i64,
    title: String,
    agent: String,
    lines: Vec<(String, String)>,
}

/// The loopback ports this computer announced as previews: the dev servers its threads' `App:` lines named. They
/// are all an admitted computer may reach on this one.
fn previews(store: &Store) -> R<Vec<u16>> {
    Ok((store.threads().map_err(e)?.iter())
        .filter_map(|t| crate::live::thread_app_url(store, t.id))
        .filter_map(|url| loopback_port(&url))
        .collect())
}

/// The port of an `http(s)://localhost:<port>` or `127.0.0.1:<port>` URL.
fn loopback_port(url: &str) -> Option<u16> {
    let url = url.trim().to_ascii_lowercase();
    let rest = (url.strip_prefix("http://")).or_else(|| url.strip_prefix("https://"))?;
    let (host, port) = rest.split(['/', '?', '#']).next()?.rsplit_once(':')?;
    matches!(host, "localhost" | "127.0.0.1").then(|| port.parse().ok())?
}

fn accept(store: &Store, from: KeyId, hash: &str, bytes: &[u8]) -> R<Value> {
    if sha256_hex(&[bytes]) != hash {
        return Err("Invalid handoff digest".into());
    }
    let t: Thread = crate::json_from_slice(bytes).map_err(e)?;
    if t.lines.len() > 10000
        || t.lines
            .iter()
            .any(|(role, _)| !matches!(role.as_str(), "user" | "assistant" | "agent"))
    {
        return Err("Invalid thread transcript".into());
    }
    let marker = format!("connect.handoff.{}.{hash}", from.to_hex());
    if let Some(id) = store.kv(&marker).map_err(e)? {
        return Ok(json!({"thread":id}));
    }
    let id = store.create_thread(&t.title, &t.agent, None).map_err(e)?;
    let save = || -> R<()> {
        for (role, body) in t.lines {
            if role == "agent" {
                store.add_text_events(id, &[body]).map_err(e)?;
            } else {
                store.add_message(id, &role, "text", &body).map_err(e)?;
            }
        }
        store.set_kv(&marker, &id.to_string()).map_err(e)
    };
    if let Err(why) = save() {
        let _ = store.discard_thread(id);
        return Err(why);
    }
    Ok(json!({"thread":id.to_string()}))
}

impl Connect {
    pub(crate) fn update(&self, keys: &[KeyId]) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active = keys.to_vec();
        state.retain();
    }

    pub(crate) fn remove(&self, key: &str) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active.retain(|k| k.to_hex() != key);
        state.retain();
    }

    /// The update another computer asked for, once: the pump hands it to the app as `connect://update`.
    pub(crate) fn take_update(&self) -> Option<String> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .update
            .take()
    }

    #[cfg(test)]
    pub(crate) fn io_answered(&self) -> u64 {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).io
    }

    /// The previews, read again unless a fresh read already lists `port`.
    fn previews(&self, store: &Mutex<Store>, port: u16) -> R<Vec<u16>> {
        if let Some((at, ports)) = &self.state.lock().map_err(e)?.previews {
            if at.elapsed() < PREVIEWS_FRESH && ports.contains(&port) {
                return Ok(ports.clone());
            }
        }
        let ports = previews(&*store.lock().map_err(e)?)?;
        self.state.lock().map_err(e)?.previews = Some((Instant::now(), ports.clone()));
        Ok(ports)
    }

    /// Where the app saves pasted pictures, which `connect.pasted` reads from; none reads nothing.
    pub fn set_attachments(&self, dir: Option<std::path::PathBuf>) {
        if let Ok(mut s) = self.state.lock() {
            s.attachments = dir;
        }
    }

    pub(crate) fn check(&self, peers: &Peers, key: KeyId) -> R<()> {
        if !self.state.lock().map_err(e)?.active.contains(&key)
            || !peers.with_quiet(|m| Ok(m.answering_keys().contains(&key)))?
        {
            return Err("Only an admitted computer can use Connect".into());
        }
        Ok(())
    }

    pub(crate) fn answer(
        &self,
        store: &Mutex<Store>,
        peers: &Peers,
        from: KeyId,
        method: &str,
        args: &Value,
    ) -> R<Value> {
        self.check(peers, from)?;
        super::check_remote_method(method)?;
        if method == "connect.thread_dev_actions" {
            use sequence_core::envapi::thread;
            let uid = args["thread"].as_str().ok_or("Missing thread")?;
            let folder =
                thread::thread_folder(&*store.lock().map_err(e)?, uid).map_err(|e| e.message)?;
            let Some(path) = thread::display_folder(&folder) else {
                return Ok(Value::Null);
            };
            let Some(running) = self.dev_actions.get().and_then(|count| count(&folder)) else {
                return Ok(Value::Null);
            };
            self.check(peers, from)?;
            return Ok(json!({"folder":path, "running":running}));
        }
        if matches!(method, "connect.thread_models" | "connect.models") {
            let mut offered = peers
                .with_quiet(|m| Ok(m.dev.agents.iter().map(|a| a.2.clone()).collect::<Vec<_>>()))?;
            let current = if method == "connect.models" {
                None
            } else {
                let uid = args["thread"].as_str().ok_or("Missing thread")?;
                let db = store.lock().map_err(e)?;
                let id = sequence_core::envapi::thread::owned(&db, uid).map_err(|e| e.message)?;
                offered.retain(|provider| {
                    sequence_core::workspace_rules::agent_barred(&db, id, provider).is_none()
                });
                db.thread_side(id).map_err(e)?
            };
            let reg = crate::Api::list_models();
            let providers = (reg.providers.into_iter())
                .filter(|p| offered.contains(&p.id))
                .map(|p| super::thread_files::OwnerProvider {
                    id: p.id,
                    name: p.name,
                    source: p.source,
                    models: p.models,
                })
                .collect();
            self.check(peers, from)?;
            return serde_json::to_value(super::thread_files::OwnerModels {
                providers,
                effort_labels: reg.effort_labels,
                current,
            })
            .map_err(e);
        }
        let attachments = self.state.lock().map_err(e)?.attachments.clone();
        if let Some(read) = super::thread_files::answer(store, attachments.as_deref(), method, args)
        {
            return read;
        }
        if method == "connect.info" {
            let providers = peers
                .with_quiet(|m| Ok(m.dev.agents.iter().map(|a| a.2.clone()).collect::<Vec<_>>()))?;
            return Ok(
                json!({"os":std::env::consts::OS,"providers":providers,"version":env!("CARGO_PKG_VERSION")}),
            );
        }
        // Read before taking the Connect state, as `connect.take` writes after leaving it.
        let target = match method {
            "connect.open" | "connect.preview" => {
                let (port, allowed) = if let Some(thread) = args.get("thread") {
                    if args.get("port").is_some() {
                        return Err("A machine port is not a preview for a specific thread".into());
                    }
                    let port = serde_json::from_value(args["thread_port"].clone()).map_err(e)?;
                    let uid = thread.as_str().ok_or("Missing thread")?;
                    let db = store.lock().map_err(e)?;
                    let id =
                        sequence_core::envapi::thread::owned(&db, uid).map_err(|e| e.message)?;
                    let url =
                        crate::live::thread_app_url(&db, id).ok_or("No preview for this thread")?;
                    (port, vec![loopback_port(&url).ok_or("Invalid preview")?])
                } else {
                    if args.get("thread_port").is_some() {
                        return Err("Missing thread".into());
                    }
                    let port = serde_json::from_value(args["port"].clone()).map_err(e)?;
                    (port, self.previews(store, port)?)
                };
                Some(
                    LoopbackGuard::with_allowed_ports(from, allowed)
                        .validate_port(port)
                        .map_err(|_| {
                            format!("Port {port} is not a preview on this computer: only a dev server one of its threads announced can be opened from another computer")
                        })?,
                )
            }
            _ => None,
        };
        let mut state = self.state.lock().map_err(e)?;
        state.retain();
        if !state.active.contains(&from) {
            return Err("Admission ended".into());
        }
        if method == "connect.update" {
            // Only a version crosses: this computer's own updater checks the signed release and installs it.
            state.update = Some(release_version(
                args["version"].as_str().unwrap_or_default(),
            )?);
            drop(state);
            peers.wake().notify();
            return Ok(json!({"queued":true}));
        }
        if method == "connect.take" {
            let hash = args["hash"].as_str().ok_or("Missing digest")?;
            let offset = args["offset"].as_u64().ok_or("Missing offset")?;
            let part = STANDARD
                .decode(args["bytes"].as_str().ok_or("Missing bytes")?)
                .map_err(e)?;
            if hash.len() != 64
                || part.len() > PART
                || part.is_empty()
                || offset >= (PART * MAX_PARTS) as u64
            {
                return Err("Invalid handoff part".into());
            }
            let upload = (from, hash.to_string());
            if offset == 0 {
                if state.uploads.len() >= 4 && !state.uploads.contains_key(&upload) {
                    return Err("Too many handoffs".into());
                }
                state
                    .uploads
                    .insert(upload.clone(), (vec![], Instant::now()));
            }
            let (data, at) = state.uploads.get_mut(&upload).ok_or("Unknown handoff")?;
            if data.len() as u64 != offset || data.len() + part.len() > PART * MAX_PARTS {
                return Err("Invalid handoff sequence".into());
            }
            data.extend(part);
            *at = Instant::now();
            if args["last"] != true {
                return Ok(Value::Null);
            }
            let (data, _) = state.uploads.remove(&upload).ok_or("Missing handoff")?;
            drop(state);
            let db = store.lock().map_err(e)?;
            self.check(peers, from)?;
            return accept(&db, from, hash, &data);
        }
        let stream = || -> R<(KeyId, u32)> {
            Ok((from, serde_json::from_value(args["id"].clone()).map_err(e)?))
        };
        match (method, target) {
            ("connect.preview", Some(_)) => Ok(args["thread"].clone()),
            ("connect.open", Some(target)) => {
                if state.sockets.len() >= MAX_ACTIVE_TUNNELS {
                    return Err("Too many preview streams".into());
                }
                let id = getrandom::u32().map_err(e)?;
                if state.sockets.contains_key(&(from, id)) {
                    return Err("Duplicate preview stream".into());
                }
                let tcp =
                    TcpStream::connect_timeout(&target, Duration::from_millis(500)).map_err(e)?;
                tcp.set_nonblocking(true).map_err(e)?;
                state.sockets.insert((from, id), (tcp, Instant::now()));
                Ok(json!(id))
            }
            ("connect.close", _) => {
                state.sockets.remove(&stream()?);
                Ok(Value::Null)
            }
            ("connect.io", _) => {
                state.io += 1;
                let (tcp, at) = state
                    .sockets
                    .get_mut(&stream()?)
                    .ok_or("Preview stream closed")?;
                let data = STANDARD
                    .decode(args["bytes"].as_str().ok_or("Missing bytes")?)
                    .map_err(e)?;
                if data.len() > MAX_TUNNEL_CHUNK {
                    return Err("Preview chunk too large".into());
                }
                let written = match tcp.write(&data) {
                    Err(e) if e.kind() == ErrorKind::WouldBlock => 0,
                    result => result.map_err(e)?,
                };
                let mut bytes = vec![0; MAX_TUNNEL_CHUNK];
                let (n, closed) = match tcp.read(&mut bytes) {
                    Err(e) if e.kind() == ErrorKind::WouldBlock => (0, false),
                    Ok(n) => (n, n == 0),
                    Err(why) => return Err(e(why)),
                };
                if n + written > 0 {
                    *at = Instant::now()
                }
                Ok(json!({"written":written,"bytes":STANDARD.encode(&bytes[..n]),"closed":closed}))
            }
            _ => Err("Unknown Connect method".into()),
        }
    }
}

/// A release version, three whole numbers with an optional leading `v`, without the `v`.
fn release_version(v: &str) -> R<String> {
    let v = v.strip_prefix('v').unwrap_or(v);
    let parts: Vec<&str> = v.split('.').collect();
    let whole = |p: &&str| {
        !p.is_empty()
            && p.len() <= 9
            && p.bytes().all(|b| b.is_ascii_digit())
            && (p.len() == 1 || !p.starts_with('0'))
    };
    if parts.len() != 3 || !parts.iter().all(whole) {
        return Err("Not a release version".into());
    }
    Ok(v.to_string())
}

/// Ask computer `key` to update itself to `version` (Settings, "Update all online machines").
pub fn update(api: &Api, key: &str, version: &str) -> R<Value> {
    let key = KeyId::from_hex(key).ok_or("Invalid computer key")?;
    let version = release_version(version)?;
    let peers = api.peers()?;
    ask(&peers, key, "connect.update", json!({"version":version}))
}

fn ask(peers: &Peers, key: KeyId, method: &str, args: Value) -> R<Value> {
    peers.connect.check(peers, key)?;
    peers
        .env()
        .ok_or(super::env::NOT_READY)?
        .call(key, method, args, seq_peer::env::TIMEOUT)
        .map_err(|r| r.message)
}

pub fn info(api: &Api, key: KeyId) -> R<Value> {
    let peers = api.peers()?;
    peers.connect.check(&peers, key)?;
    let start = Instant::now();
    let mut v = peers
        .env()
        .ok_or(super::env::NOT_READY)?
        .call(key, "connect.info", json!({}), Duration::from_secs(2))
        .map_err(|r| r.message)?;
    if !v.is_object() {
        return Err("Invalid computer information".into());
    }
    v["rtt_ms"] = json!(start.elapsed().as_millis());
    Ok(v)
}

/// How long Test connection waits for the other computer: a relay round trip fits, and the person is not left waiting.
pub const PING_WAIT: Duration = Duration::from_secs(3);

/// What Test connection found for one of the person's computers (`connect.ping`, docs/CORE-API.md).
#[derive(Debug, Serialize)]
pub struct Ping {
    pub reachable: bool,
    /// The path a message takes now; `mailbox` when there is no live link. None until admission is confirmed: a
    /// computer that is not admitted is told nothing about the link, not even whether one is live.
    pub transport: Option<TransportRung>,
    pub rtt_ms: Option<u64>,
    pub os: Option<String>,
    pub version: Option<String>,
    /// The agent CLIs that computer runs, as it answered.
    pub providers: Vec<String>,
    /// Why it cannot take work now, and what the person can do about it; both none when it can.
    pub problem: Option<String>,
    pub hint: Option<String>,
}

impl Ping {
    fn down(transport: Option<TransportRung>, problem: String, hint: String) -> Ping {
        Ping {
            reachable: false,
            transport,
            rtt_ms: None,
            os: None,
            version: None,
            providers: vec![],
            problem: Some(problem),
            hint: Some(hint),
        }
    }
}

/// The report when the account could not confirm, within [`PING_WAIT`], which computers are admitted.
pub fn unconfirmed() -> Ping {
    Ping::down(
        None,
        "Nova Connect could not confirm this computer's admissions in time.".into(),
        "Check this computer is online, then test again.".into(),
    )
}

fn not_admitted(name: &str) -> Ping {
    Ping::down(
        None,
        format!("{name} is not admitted on this computer."),
        format!("Admit {name} under Machines, or sign in to Nova Connect on both computers with the same account."),
    )
}

/// Test whether computer `key` (named `name`) can take work from this one now, waiting at most `wait` for it. Always a
/// report. Admission is checked before asking and again once the answer is in, so a computer revoked meanwhile gets
/// none of it.
pub fn ping(api: &Api, key: KeyId, name: &str, wait: Duration) -> Ping {
    let deadline = Instant::now() + wait;
    let peers = match api.peers() {
        Ok(p) => p,
        Err(why) => {
            return Ping::down(
                None,
                why,
                "Restart Nova on this computer, then test again.".into(),
            )
        }
    };
    if peers.connect.check(&peers, key).is_err() {
        return not_admitted(name);
    }
    let Some(env) = peers.env() else {
        return Ping::down(
            None,
            super::env::NOT_READY.into(),
            "Wait a few seconds while Nova connects, then test again.".into(),
        );
    };
    let start = Instant::now();
    let remaining = deadline.saturating_duration_since(start);
    let answer = env.call(key, "connect.info", json!({}), remaining);
    let rtt = start.elapsed().as_millis() as u64;
    if peers.connect.check(&peers, key).is_err() {
        return not_admitted(name);
    }
    let path = (peers.with_quiet(|m| Ok(transport_rung(m.path_to(key), false))))
        .unwrap_or(TransportRung::Mailbox);
    match answer {
        Ok(v) => {
            let text = |k: &str| v[k].as_str().map(String::from);
            let providers: Vec<String> = (v["providers"].as_array().into_iter().flatten())
                .filter_map(|p| p.as_str().map(String::from))
                .collect();
            let idle = providers.is_empty();
            Ping {
                reachable: true,
                transport: Some(path),
                rtt_ms: Some(rtt),
                os: text("os"),
                version: text("version"),
                providers,
                problem: idle.then(|| format!("{name} has no agent CLI set up, so it cannot run a thread.")),
                hint: idle.then(|| format!("Install Claude Code, Codex or another agent CLI on {name}, then test again.")),
            }
        }
        Err(r) => {
            let (problem, hint) = unreachable(name, path, &r);
            let shown = (r.code != "connect").then_some(path);
            Ping::down(shown, problem, hint)
        }
    }
}

/// What a refused or unanswered ping means for the person, and what to do about it.
fn unreachable(name: &str, transport: TransportRung, r: &Refusal) -> (String, String) {
    match (r.code.as_str(), transport) {
        ("offline", TransportRung::Mailbox) => (
            format!("{name} is offline."),
            format!("Open Nova on {name} and check it is connected to the internet, then test again."),
        ),
        ("offline", _) => (
            format!("{name} is connected but did not answer in time."),
            format!("Nova on {name} may be busy or out of date: update or restart Nova there, then test again."),
        ),
        ("connect", _) => (
            format!("{name} refused this computer: {}", r.message),
            format!("On {name}, open Machines and check this computer is admitted, then test again."),
        ),
        _ => (
            format!("{name} could not answer: {}", r.message),
            "Update Nova on both computers to the same release, then test again.".into(),
        ),
    }
}

pub fn handoff(api: &Api, key: &str, thread: i64) -> R<Value> {
    let key = KeyId::from_hex(key).ok_or("Invalid computer key")?;
    let peers = api.peers()?;
    peers.connect.check(&peers, key)?;
    let data = {
        let db = api.store.lock().map_err(e)?;
        super::check_shareable(&db, thread)?;
        let t = db.thread(thread).map_err(e)?.ok_or("Unknown thread")?;
        let hide = super::sanitize::Hide::for_thread(
            &db,
            thread,
            &api.live.get().ok_or("Missing profile")?.home,
        );
        let rows = db.messages(thread, 0, 10001).map_err(e)?;
        if rows.len() > 10000 {
            return Err("Thread too large for handoff".into());
        }
        // Join deltas before scrubbing so a folder split across two events stays hidden.
        let mut lines: Vec<(String, String)> = Vec::new();
        for row in rows.into_iter().filter(|r| r.kind == "text") {
            match row.role.as_str() {
                "agent" => {
                    let AgentEvent::Text { delta, .. } =
                        crate::json_from_str(&row.body).map_err(e)?
                    else {
                        return Err("Invalid agent text".into());
                    };
                    if let Some((role, body)) = lines.last_mut() {
                        if role == "agent" {
                            body.push_str(&delta);
                            continue;
                        }
                    }
                    lines.push((row.role, delta));
                }
                "user" | "assistant" => lines.push((row.role, row.body)),
                _ => {}
            }
        }
        for (_, body) in &mut lines {
            *body = hide.scrub(body);
        }
        crate::json_to_vec(&Thread {
            source: thread,
            title: hide.scrub(&t.title),
            agent: t.agent,
            lines,
        })
        .map_err(e)?
    };
    if data.len() > PART * MAX_PARTS {
        return Err("Thread too large for handoff".into());
    }
    let hash = sha256_hex(&[&data]);
    let mut reply = Value::Null;
    for (i, bytes) in data.chunks(PART).enumerate() {
        reply = ask(
            &peers,
            key,
            "connect.take",
            json!({"hash":hash,"offset":i*PART,"bytes":STANDARD.encode(bytes),"last":(i+1)*PART>=data.len()}),
        )?;
    }
    reply["thread"]
        .as_str()
        .ok_or("Handoff was not acknowledged")?;
    Ok(reply)
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Preview {
    key: KeyId,
    port: u16,
    // The local id for rechecking ownership, the portable id for the host.
    thread: Option<(i64, String)>,
}

impl Preview {
    fn args(&self) -> Value {
        match &self.thread {
            // An older host ignores thread and dials any announced port, even after reconnect.
            Some((_, uid)) => json!({"thread_port":self.port,"thread":uid}),
            None => json!({"port":self.port}),
        }
    }

    fn check(&self, peers: &Peers, store: &Mutex<Store>) -> R<()> {
        if let Some((id, uid)) = &self.thread {
            let db = store.lock().map_err(e)?;
            let host = preview_host(&db, *id)?;
            if host.key != self.key || host.uid != *uid || db.thread_with_uid(uid)? != Some(*id) {
                return Err(HOST_OFFLINE.into());
            }
            drop(db);
            if !super::env::links(peers).contains_key(&self.key) {
                return Err(HOST_OFFLINE.into());
            }
        }
        peers.connect.check(peers, self.key)
    }
}

fn preview_host(db: &Store, id: i64) -> R<Host> {
    confirmed_host(
        db,
        id,
        db.preview_route(id)
            .map_err(e)?
            .and_then(|r| r.owner)
            .ok_or(HOST_OFFLINE)?,
    )
}

pub fn thread_port_forward(
    api: &Api,
    expected: &str,
    port: u16,
    id: i64,
    preview_uid: &str,
) -> R<String> {
    let Host { key, uid } = preview_host(&*api.store.lock().map_err(e)?, id)?;
    if key.to_hex() != expected || uid != preview_uid {
        return Err(HOST_OFFLINE.into());
    }
    listen(
        api,
        Preview {
            key,
            port,
            thread: Some((id, uid)),
        },
    )
}

pub fn port_forward(api: &Api, key: &str, port: u16) -> R<String> {
    let key = KeyId::from_hex(key).ok_or("Invalid machine key")?;
    listen(
        api,
        Preview {
            key,
            port,
            thread: None,
        },
    )
}

fn listen(api: &Api, preview: Preview) -> R<String> {
    let Preview { key, port, .. } = preview;
    LoopbackGuard::new(key).validate_port(port).map_err(e)?;
    let peers = api.peers()?;
    // The other computer says why it will not serve a port now, not the browser later.
    preview.check(&peers, &api.store)?;
    let reply = ask(&peers, key, "connect.preview", preview.args())?;
    // Only a host that confirmed the portable id may authorize a listener.
    if preview
        .thread
        .as_ref()
        .is_some_and(|(_, uid)| reply != *uid)
    {
        return Err("The host did not confirm this thread's preview".into());
    }
    preview.check(&peers, &api.store)?;
    let mut state = peers.connect.state.lock().map_err(e)?;
    if let Some(local) = state.listeners.get(&preview) {
        return Ok(format!("http://127.0.0.1:{local}"));
    }
    if state.listeners.len() >= MAX_ACTIVE_TUNNELS {
        return Err("Too many previews".into());
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(e)?;
    listener.set_nonblocking(true).map_err(e)?;
    let addr = listener.local_addr().map_err(e)?;
    let p = peers.clone();
    let store = std::sync::Arc::downgrade(&api.store);
    state.listeners.insert(preview.clone(), addr.port());
    drop(state);
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let mut workers = vec![];
        while last.elapsed() < IDLE && p.connect.check(&p, key).is_ok() {
            workers.retain(|w: &std::thread::JoinHandle<()>| !w.is_finished());
            match listener.accept() {
                Ok((tcp, _)) if workers.len() < MAX_ACTIVE_TUNNELS => {
                    last = Instant::now();
                    let p = p.clone();
                    let preview = preview.clone();
                    let store = store.clone();
                    workers.push(std::thread::spawn(move || {
                        if let Some(store) = store.upgrade() {
                            let _ = forward(&p, &preview, &store, tcp);
                        }
                    }));
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(30))
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        if let Ok(mut s) = p.connect.state.lock() {
            if s.listeners.get(&preview) == Some(&addr.port()) {
                s.listeners.remove(&preview);
            }
        }
    });
    Ok(format!("http://{addr}"))
}

fn forward(peers: &Peers, preview: &Preview, store: &Mutex<Store>, mut tcp: TcpStream) -> R<()> {
    let key = preview.key;
    // Accepted from a nonblocking listener, the socket is nonblocking too on Windows, and a read would not wait.
    tcp.set_nonblocking(false).map_err(e)?;
    let mut wait = FAST;
    tcp.set_read_timeout(Some(wait)).map_err(e)?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(e)?;
    preview.check(peers, store)?;
    let id = ask(peers, key, "connect.open", preview.args())?;
    let mut run = || -> R<()> {
        let mut buf = vec![0; MAX_TUNNEL_CHUNK];
        let mut pending = Vec::new();
        let mut active = Instant::now();
        while active.elapsed() < IDLE {
            if pending.is_empty() {
                // Waits up to `wait` for the browser, and wakes the moment it sends.
                match tcp.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => pending.extend_from_slice(&buf[..n]),
                    Err(err)
                        if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(why) => return Err(e(why)),
                }
            }
            let reply = ask(
                peers,
                key,
                "connect.io",
                json!({"id":id,"bytes":STANDARD.encode(&pending)}),
            )?;
            let n = serde_json::from_value::<usize>(reply["written"].clone()).map_err(e)?;
            if n > pending.len() {
                return Err("Invalid preview acknowledgement".into());
            }
            pending.drain(..n);
            let data = STANDARD
                .decode(reply["bytes"].as_str().ok_or("Missing preview response")?)
                .map_err(e)?;
            if data.len() > MAX_TUNNEL_CHUNK {
                return Err("Preview response too large".into());
            }
            let moved = n + data.len() > 0;
            if moved {
                active = Instant::now()
            }
            let next = if moved || !pending.is_empty() {
                FAST
            } else {
                (wait * 5).min(SLOW)
            };
            if next != wait {
                wait = next;
                tcp.set_read_timeout(Some(wait)).map_err(e)?;
            }
            tcp.write_all(&data).map_err(e)?;
            if reply["closed"] == true {
                break;
            }
        }
        Ok(())
    };
    let result = run();
    let _ = ask(peers, key, "connect.close", json!({"id":id}));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With no live link the person is told the computer is offline; with one, that Nova there did not answer.
    #[test]
    fn an_unanswered_ping_names_the_likely_cause_by_the_path() {
        let off = Refusal::new("offline", "That computer did not answer.");
        let (problem, hint) = unreachable("Studio", TransportRung::Mailbox, &off);
        assert_eq!(problem, "Studio is offline.");
        assert!(hint.contains("connected to the internet"), "{hint}");
        for path in [
            TransportRung::Lan,
            TransportRung::Direct,
            TransportRung::Relay,
        ] {
            let (problem, hint) = unreachable("Studio", path, &off);
            assert!(problem.contains("did not answer in time"), "{problem}");
            assert!(hint.contains("restart Nova there"), "{hint}");
        }
        let (problem, hint) = unreachable(
            "Studio",
            TransportRung::Lan,
            &Refusal::new("not_found", "Unknown method"),
        );
        assert_eq!(problem, "Studio could not answer: Unknown method");
        assert!(hint.contains("Update Nova"), "{hint}");
    }
}
