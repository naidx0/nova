//! Phone access: the person's phone or browser reaches this computer's threads, end to end encrypted, with no server to
//! set up (crates/seq-remote). A paired phone is one more window of the persistent host (host.rs) that may make only
//! the calls in [`CALLS`] and hears only the events in [`hears`].
//!
//! A device paired with a computer link is the person's own second computer ([`Role::Computer`], its end is
//! computers.rs). It is a window like the desktop's: every call but [`HERE_ONLY`], and every event. The role is fixed
//! when this computer makes the code and is kept with the device. Nothing the device says changes it.
//!
//! Off until the person turns it on. Then one endpoint listens under a key of its own, kept in the OS credential store.
//! `phone.json` in the data folder holds the switch and the paired devices' public keys, nothing secret.
use futures_util::StreamExt;
use seq_remote::iroh::endpoint::{self, Connection};
use seq_remote::iroh::{Endpoint, SecretKey};
use seq_remote::pairing::Pairing;
use seq_remote::ticket::{hex, SECRET};
use seq_remote::wire::{read, write, Hello, Role, Welcome, COMPUTER, HELLO, TO_HOST, VERSION};
use seq_remote::Ticket;
use seq_shell::{e, Api, R};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    sync::{mpsc, OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

/// Where the phone page is served: GitHub Pages under a name of its own, so no other site shares the browser storage
/// that holds a device's key. The code travels in the fragment, which is never sent to it.
pub const PAGE: &str = "https://go.trysequence.app/";
/// What a computer link starts with.
pub const COMPUTER_LINK: &str = "nova-computer";
pub const LABEL: &str = "phone-access";
/// Devices one computer remembers, and phones connected at once. As many computers may be, so neither takes the other's
/// places. The host keeps window places for the desktop.
const MAX_DEVICES: usize = 16;
pub const MAX_LIVE: usize = 4;
const HANDSHAKE: Duration = Duration::from_secs(10);
const RELAY: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 10_000 });
/// How long the far end of a slow relay gets to take a frame of `len` bytes before its connection is dropped.
pub fn take(len: usize) -> Duration {
    Duration::from_secs(30 + len as u64 / 100_000)
}

/// The largest reply a phone is sent, and the most bytes that may wait for one slow phone.
const REPLY: usize = 8 * 1024 * 1024;
/// The messages of one page of a thread: the bytes they may take, and how many.
const PAGE_BYTES: usize = 4 * 1024 * 1024;
const PAGE_ROWS: i64 = 200;
pub const ELSEWHERE: &str = "Do this on the computer.";

/// What a second computer may not ask for, whole or by its first part. Everything else a desktop window may ask for,
/// it may too.
pub const HERE_ONLY: &[&str] = &[
    // Ends the host for everyone who uses it.
    "host.",
    // Who may reach this computer, and which computers it reaches, is decided at it.
    "phone.",
    "computers.",
    // The page in this computer's own preview, which its desktop window reports and an agent looks at.
    "preview.state",
    "preview.share",
    "preview.inspect",
    "preview.answer",
    // The app that swaps itself for the downloaded one is this computer's own.
    "update_download",
    "update_unpack",
    // Sign-ins that open a browser on this computer's screen and wait for it to come back here.
    "accounts_login",
    "accounts_connect",
    "accounts_connect_own",
    "accounts_sign_in_again",
    "connector_sign_in",
    "oauth_start",
    "oauth_finish",
    "browser_use",
    // "Does this number match the one on the other screen?", asked of the person in front of this one.
    "devices_answer",
    "devices_confirm",
    "connect.admit",
    "connect.invite_allow",
    "account_admit",
];

fn computer_may(method: &str) -> bool {
    !(HERE_ONLY.iter()).any(|no| *no == method || (no.ends_with('.') && method.starts_with(no)))
}

/// What a phone may ask for, each with the arguments it may give: read threads and usage, drive a thread, answer a
/// question. Never settings, accounts, credentials, connectors, pairing, terminals or this computer's other files. An
/// argument that is not listed refuses the call. A call that takes `thread` must name one, so it never falls back to a
/// folder; only a new thread says where it starts.
pub const CALLS: &[(&str, &[&str])] = &[
    ("action", &["thread", "action"]),
    ("answer", &["thread", "id", "decision", "reason", "answers"]),
    ("artifact", &["thread", "id"]),
    ("changes", &["thread"]),
    ("detail", &["thread", "limit", "before"]),
    ("home", &[]),
    ("models", &[]),
    ("patch", &["thread", "name"]),
    (
        "send",
        &[
            "thread_id",
            "project",
            "machine",
            "worktree",
            "provider",
            "model",
            "effort",
            "text",
        ],
    ),
    ("stop", &["thread"]),
    ("stopChild", &["thread", "id"]),
    ("turnChanges", &["thread"]),
    ("usage", &[]),
    ("watch_threads", &["threads"]),
];

/// Whether a phone may make this call with these arguments.
pub fn may(method: &str, p: &Value) -> bool {
    let Some((_, args)) = CALLS.iter().find(|(m, _)| *m == method) else {
        return false;
    };
    let known = match p {
        Value::Null => true,
        Value::Object(o) => o
            .iter()
            .all(|(k, v)| v.is_null() || args.contains(&k.as_str())),
        _ => false,
    };
    let id = |v: &Value| {
        v.as_str()
            .and_then(|t| t.parse().ok())
            .is_some_and(|n: i64| n > 0)
    };
    known
        && (!args.contains(&"thread") || id(&p["thread"]))
        && (method != "send"
            || if p["thread_id"].is_null() {
                // Which folders: `registered`, once the store can be read.
                p["project"].is_string() && (p["machine"].is_null() || p["machine"] == "local")
            } else {
                // A thread keeps its folder, its computer and what it may do.
                id(&p["thread_id"])
                    && p["project"].is_null()
                    && p["machine"].is_null()
                    && p["worktree"] != true
            })
}

/// A device's right to act, taken back the moment the person removes it or turns access off. A call that waits for a
/// thread asks again before it runs.
#[derive(Clone, Default)]
pub struct Session {
    ended: Arc<AtomicBool>,
    role: Role,
}

impl Session {
    fn new(role: Role) -> Self {
        Session {
            role,
            ..Session::default()
        }
    }

    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    fn end(&self) {
        self.ended.store(true, Ordering::Release);
    }

    pub fn is_phone(&self) -> bool {
        self.role == Role::Phone
    }

    pub fn may(&self, method: &str, p: &Value) -> bool {
        match self.role {
            Role::Phone => may(method, p),
            Role::Computer => computer_may(method),
        }
    }

    /// The largest frame it is sent, and the most bytes that may wait for it.
    fn reply(&self) -> usize {
        match self.role {
            Role::Phone => REPLY,
            Role::Computer => COMPUTER,
        }
    }

    /// A reply as it goes to the device. One the link cannot carry becomes that call's own error, not a dropped
    /// connection.
    pub fn frame(&self, reply: Value) -> String {
        let text = reply.to_string();
        if text.len() <= self.reply() {
            return text;
        }
        let why = match self.role {
            Role::Phone => "This is too long to send to a phone. Open it on the computer.",
            Role::Computer => "This is too long to send to another computer. Open it on that one.",
        };
        json!({"jsonrpc":"2.0","id":reply["id"],"error":{"code":-32000,"message":why}}).to_string()
    }

    /// Run a call the device may make, and keep from its reply what a phone has no use for.
    pub fn run(
        &self,
        api: &Api,
        method: &str,
        mut p: Value,
        call: impl FnOnce(Value) -> R<Value>,
    ) -> R<Value> {
        if self.role == Role::Computer {
            return if self.ended() {
                Err(ELSEWHERE.into())
            } else {
                call(p)
            };
        }
        if method == "send" && p["thread_id"].is_null() {
            let path = p["project"].as_str().unwrap_or_default();
            if !api.projects_list()?.iter().any(|row| row.path == path) {
                return Err("Add that project on the computer first.".into());
            }
        }
        let rows = p["limit"].as_i64().unwrap_or(PAGE_ROWS).clamp(1, PAGE_ROWS);
        if method == "detail" {
            // One more than a page says whether there is another.
            p["limit"] = json!(rows + 1);
        }
        if self.ended() {
            return Err(ELSEWHERE.into());
        }
        let mut out = call(p)?;
        match method {
            "detail" => page(&mut out, rows as usize),
            "models" => only(&mut out, &["providers", "configured", "defaults"]),
            "usage" => plans(&mut out),
            _ => {}
        }
        Ok(out)
    }
}

fn only(v: &mut Value, keys: &[&str]) {
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| keys.contains(&k.as_str()));
    }
}

/// Usage as totals and plan windows. An account is a number, and only where a provider has several: its name can be an
/// email address.
fn plans(usage: &mut Value) {
    only(usage, &["summary", "limits"]);
    only(
        &mut usage["summary"],
        &["daily", "daily_models", "d7", "d30", "d90"],
    );
    let limits = usage["limits"].as_array().cloned().unwrap_or_default();
    let mut seen = HashMap::<String, usize>::new();
    let shown = limits.iter().map(|l| {
        let nth = seen.entry(l["provider"].to_string()).or_default();
        *nth += 1;
        let several = limits.iter().filter(|o| o["provider"] == l["provider"]).count() > 1;
        let label = if several { format!("Account {nth}") } else { String::new() };
        json!({"provider":l["provider"],"plan":l["plan"],"windows":l["windows"],"state":l["state"],"reason":l["reason"],"account_id":nth.to_string(),
            "account_label":label})
    });
    usage["limits"] = shown.collect();
}

/// Keep the newest messages that fit one page. `earlier` says the phone can ask for the ones `before` the first.
fn page(detail: &mut Value, rows: usize) {
    let cut = detail["imported"]["truncated"] == true;
    let Some(messages) = detail["messages"].as_array_mut() else {
        return;
    };
    let mut bytes = 0;
    let keep = (messages.iter().rev().take(rows))
        .take_while(|m| {
            bytes += m.to_string().len();
            bytes <= PAGE_BYTES
        })
        .count()
        // One message larger than a page still goes, up to the largest reply.
        .max(1)
        .min(messages.len());
    let earlier = cut || messages.len() > rows || keep < messages.len();
    messages.drain(..messages.len() - keep);
    detail["earlier"] = json!(earlier);
}

/// Whether a phone that has `open` threads on screen hears `topic`. Streamed text goes only to the thread it shows.
pub fn hears(topic: &str, thread: Option<i64>, open: &[i64]) -> bool {
    match topic {
        "thread://event" => thread.is_some_and(|t| open.contains(&t)),
        _ => {
            [
                "thread://",
                "threads://",
                "queue://",
                "usage://",
                "providers://",
            ]
            .iter()
            .any(|p| topic.starts_with(p))
                || topic == "peers://device_question"
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Device {
    key: String,
    name: String,
    /// A device saved before there were roles is a phone.
    #[serde(default)]
    role: Role,
    added_ms: i64,
    seen_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    on: bool,
    #[serde(default)]
    devices: Vec<Device>,
}

#[derive(Default)]
struct State {
    saved: Saved,
    /// Whether a code is open; `link` is that code as the person sees it.
    codes: Pairing,
    link: Option<Shown>,
    /// Counts codes asked for and closed. One that is still being made when a later step came is never opened.
    asked: u64,
    listening: Option<Listening>,
    live: HashMap<String, Vec<(Connection, Session)>>,
    last_error: Option<String>,
}

/// The open code as the person sees it.
struct Shown {
    link: String,
    until: i64,
    role: Role,
}

impl State {
    fn close_code(&mut self) {
        self.asked += 1;
        self.codes.close();
        self.link = None;
    }

    /// End every connection of one device, or of all.
    fn cut(&mut self, key: Option<&str>) {
        self.live.retain(|k, all| {
            if key.is_some_and(|key| key != k) {
                return true;
            }
            for (conn, session) in all {
                session.end();
                conn.close(403u32.into(), b"ended");
            }
            false
        });
    }
}

struct Listening {
    ep: Endpoint,
    task: tokio::task::JoinHandle<()>,
}

/// One paired device, connected. `window` in host.rs reads requests from `rx` and writes frames to `line`.
pub struct Phone {
    pub rx: mpsc::Receiver<String>,
    pub line: Line,
}

/// The host can end a window by itself, for one that missed events. What it asked for ends with it.
impl Drop for Phone {
    fn drop(&mut self) {
        self.line.session.end();
    }
}

/// The way back to a phone, and its right to act. A finished call writes its own reply here and keeps its place among
/// the phone's calls until there is room for it, so nothing piles up in between.
#[derive(Clone)]
pub struct Line {
    tx: mpsc::Sender<(String, OwnedSemaphorePermit)>,
    room: Arc<Semaphore>,
    pub session: Session,
}

impl Line {
    fn new(session: Session) -> (Self, mpsc::Receiver<(String, OwnedSemaphorePermit)>) {
        let (tx, frames) = mpsc::channel(64);
        let room = Arc::new(Semaphore::new(session.reply()));
        (Line { tx, room, session }, frames)
    }

    /// Queue a frame, waiting while a slow device has [`Session::reply`] bytes to take. False once the device is gone,
    /// or for a frame the link cannot carry.
    pub async fn send(&self, text: String) -> bool {
        let most = self.session.reply();
        let Some(room) = (u32::try_from(text.len()).ok()).filter(|n| *n as usize <= most) else {
            return false;
        };
        let place = tokio::select! {
            place = self.room.clone().acquire_many_owned(room) => place,
            () = self.tx.closed() => return false,
        };
        match place {
            Ok(place) => self.tx.send((text, place)).await.is_ok(),
            Err(_) => false,
        }
    }
}

pub type Bind =
    Box<dyn Fn() -> futures_util::future::BoxFuture<'static, R<Endpoint>> + Send + Sync>;

pub struct Phones {
    file: PathBuf,
    name: Box<dyn Fn() -> String + Send + Sync>,
    bind: Bind,
    emit: Box<dyn Fn() + Send + Sync>,
    joined: mpsc::Sender<Phone>,
    state: Mutex<State>,
    // Turning on and off are whole steps: a second click waits for the first.
    switch: tokio::sync::Mutex<()>,
}

fn now_ms() -> i64 {
    seq_shell::routines::now_ms()
}

/// An endpoint of the app's: its key from the OS credential store, made on first use.
pub fn app_bind(label: &'static str, build: fn(SecretKey) -> endpoint::Builder) -> Bind {
    Box::new(move || {
        Box::pin(async move {
            let key = tokio::task::spawn_blocking(move || -> R<[u8; 32]> {
                if let Some(k) = seq_vault::load(label).map_err(e)? {
                    return Ok(k);
                }
                let mut k = [0; 32];
                getrandom::fill(&mut k).map_err(e)?;
                seq_vault::store(label, &k).map_err(e)?;
                Ok(k)
            })
            .await
            .map_err(e)??;
            build(SecretKey::from_bytes(&key)).bind().await.map_err(e)
        })
    })
}

/// Replace a saved list whole, so a crash leaves the old one or the new one.
pub fn keep(file: &std::path::Path, what: &impl Serialize) -> R<()> {
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(what).map_err(e)?).map_err(e)?;
    std::fs::rename(&tmp, file).map_err(e)
}

impl Phones {
    pub fn new(
        file: PathBuf,
        name: Box<dyn Fn() -> String + Send + Sync>,
        bind: Bind,
        emit: Box<dyn Fn() + Send + Sync>,
    ) -> (Arc<Self>, mpsc::Receiver<Phone>) {
        // A file that does not parse pairs nobody and listens to nobody.
        let saved = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let (joined, rx) = mpsc::channel(2 * MAX_LIVE);
        let state = State {
            saved,
            ..State::default()
        };
        (
            Arc::new(Phones {
                file,
                name,
                bind,
                emit,
                joined,
                state: Mutex::new(state),
                switch: tokio::sync::Mutex::new(()),
            }),
            rx,
        )
    }

    /// Listen again after a restart when the person left it on.
    pub async fn resume(self: &Arc<Self>) {
        let _turn = self.switch.lock().await;
        if self.with(|s| s.saved.on) {
            let _ = self.listen().await;
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Change what is saved: on disk first, so a device is never forgotten only in memory.
    fn save(&self, s: &mut State, f: impl FnOnce(&mut Saved)) -> R<()> {
        let mut next = s.saved.clone();
        f(&mut next);
        keep(&self.file, &next)?;
        s.saved = next;
        Ok(())
    }

    /// Answer a `phone.*` command. Asking for a code and closing it take their turn here, before the first wait, so a
    /// sheet closed while its code is being made leaves none open.
    pub fn call(
        self: &Arc<Self>,
        method: &str,
        p: &Value,
    ) -> impl std::future::Future<Output = R<Value>> + Send + 'static {
        let turn = self.with(|s| {
            if matches!(method, "phone.code" | "phone.code_close") {
                s.close_code();
            }
            s.asked
        });
        let (this, method, p) = (Arc::clone(self), method.to_owned(), p.clone());
        async move {
            match method.as_str() {
                "phone.status" | "phone.code_close" => {}
                "phone.set" => this.set(p["on"].as_bool().ok_or("Missing on")?).await?,
                "phone.code" => {
                    let role = match &p["role"] {
                        Value::Null => Role::Phone,
                        said => serde_json::from_value(said.clone()).map_err(e)?,
                    };
                    this.set(true).await?;
                    this.open_code(turn, role).await?;
                }
                "phone.forget" => this.forget(p["key"].as_str().ok_or("Missing key")?)?,
                _ => return Err("Unknown command".into()),
            }
            Ok(this.status())
        }
    }

    /// The code asked for or closed last. A window keeps it for the code it asked for.
    pub fn turn(&self) -> u64 {
        self.with(|s| s.asked)
    }

    /// The window that asked for this code went, and its picture with it.
    pub fn close_turn(&self, turn: u64) {
        self.with(|s| {
            if s.asked == turn {
                s.close_code();
            }
        });
    }

    fn status(&self) -> Value {
        let now = now_ms();
        self.with(|s| {
            let devices: Vec<_> = (s.saved.devices.iter())
                .map(|d| {
                    json!({"key":d.key,"name":d.name,"role":d.role,"added_ms":d.added_ms,"seen_ms":d.seen_ms,
                        "online":s.live.contains_key(&d.key)})
                })
                .collect();
            json!({
                "on": s.saved.on,
                "listening": s.listening.is_some(),
                "error": s.last_error,
                "devices": devices,
                "code": s.link.as_ref().filter(|_| s.codes.is_open(now)).map(|c| json!({
                    "link": c.link,
                    "until_ms": c.until,
                    "role": c.role,
                })),
            })
        })
    }

    async fn set(self: &Arc<Self>, on: bool) -> R<()> {
        let _turn = self.switch.lock().await;
        let turned = if on {
            self.listen().await?;
            self.with(|s| {
                if s.saved.on {
                    Ok(())
                } else {
                    self.save(s, |d| d.on = true)
                }
            })
        } else {
            self.with(|s| {
                self.save(s, |d| d.on = false)?;
                s.close_code();
                s.last_error = None;
                s.cut(None);
                Ok(())
            })
        };
        if !self.with(|s| s.saved.on) {
            // Off, or an on that could not be kept: nothing listens.
            if let Some(l) = self.with(|s| s.listening.take()) {
                l.task.abort();
                l.ep.close().await;
            }
        }
        (self.emit)();
        turned
    }

    async fn listen(self: &Arc<Self>) -> R<()> {
        if self.with(|s| s.listening.is_some()) {
            return Ok(());
        }
        match (self.bind)().await {
            Ok(ep) => {
                let task = tokio::spawn(accept(Arc::clone(self), ep.clone()));
                self.with(|s| {
                    s.last_error = None;
                    s.listening = Some(Listening { ep, task });
                });
                Ok(())
            }
            Err(why) => {
                let why = format!("Phone access could not start: {why}");
                self.with(|s| s.last_error = Some(why.clone()));
                Err(why)
            }
        }
    }

    async fn open_code(&self, turn: u64, role: Role) -> R<()> {
        let ep = self
            .with(|s| s.listening.as_ref().map(|l| l.ep.clone()))
            .ok_or("Phone access is off")?;
        // The relay makes the first dial quick. Without one the phone looks the key up.
        let _ = timeout(RELAY, ep.online()).await;
        let mut secret = [0; SECRET];
        getrandom::fill(&mut secret).map_err(e)?;
        let ticket = Ticket {
            host: ep.id(),
            relay: ep.addr().relay_urls().next().cloned(),
            secret,
        };
        self.with(|s| {
            if s.asked != turn || s.listening.is_none() {
                return;
            }
            let until = s.codes.open(secret, now_ms());
            // A computer link is no web address: it is pasted in Nova, and a browser has nothing to open.
            let page = match role {
                Role::Phone => PAGE,
                Role::Computer => COMPUTER_LINK,
            };
            s.link = Some(Shown {
                link: format!("{page}#{ticket}"),
                until,
                role,
            });
        });
        Ok(())
    }

    /// This computer's own address on the link, while it listens.
    pub fn address(&self) -> Option<String> {
        self.with(|s| (s.listening.as_ref()).map(|l| hex(l.ep.id().as_bytes())))
    }

    /// Whether a paired phone may come back: access is on and at least one is paired.
    pub fn paired(&self) -> bool {
        self.with(|s| s.saved.on && !s.saved.devices.is_empty())
    }

    fn forget(&self, key: &str) -> R<()> {
        self.with(|s| {
            self.save(s, |d| d.devices.retain(|d| d.key != key))?;
            s.cut(Some(key));
            Ok::<_, String>(())
        })?;
        (self.emit)();
        Ok(())
    }

    /// Let this connection in if its key was paired before or it holds the open code. One step under one lock: a phone
    /// removed, or access turned off, while it says hello is not among the live ones afterwards.
    fn admit(self: &Arc<Self>, key: &str, hello: &Hello, conn: &Connection) -> R<Live> {
        let now = now_ms();
        let say = Words::to(hello);
        self.with(|s| {
            if !s.saved.on {
                return Err(say.off.into());
            }
            if hello.v != VERSION {
                return Err(say.version.into());
            }
            // The role this computer keeps for the key, else the one it made the open code for. What the hello claims
            // is only held against it.
            let known = s
                .saved
                .devices
                .iter()
                .find(|d| d.key == key)
                .map(|d| d.role);
            let role = match known {
                Some(role) => role,
                None if hello.pair.is_none() => return Err(say.unknown.into()),
                None => s.link.as_ref().map_or(Role::Phone, |c| c.role),
            };
            if role != hello.role {
                return Err(say.code.into());
            }
            let live = (s.live.values().flatten()).filter(|(_, session)| session.role == role);
            if live.count() >= MAX_LIVE {
                // A device that lost its signal leaves connections the computer has not missed yet: its own oldest one
                // makes room for it, never another device's.
                let Some((old, session)) =
                    (s.live.get_mut(key)).and_then(|v| (!v.is_empty()).then(|| v.remove(0)))
                else {
                    return Err(say.full.into());
                };
                session.end();
                old.close(0u32.into(), b"replaced");
            }
            if known.is_some() {
                self.save(s, |saved| {
                    for d in saved.devices.iter_mut().filter(|d| d.key == key) {
                        d.seen_ms = now;
                    }
                })?;
            } else {
                let said = hello.pair.as_ref().ok_or(say.unknown)?;
                if s.saved.devices.len() >= MAX_DEVICES {
                    return Err(
                        "The computer has 16 paired devices. Remove one there first.".into(),
                    );
                }
                if !s.codes.redeem(said, now) {
                    return Err(say.code.into());
                }
                let name: String = (hello.name.trim().chars())
                    .filter(|c| !c.is_control())
                    .take(40)
                    .collect();
                self.save(s, |saved| {
                    saved.devices.push(Device {
                        key: key.to_owned(),
                        name: if name.is_empty() {
                            say.name.into()
                        } else {
                            name
                        },
                        role,
                        added_ms: now,
                        seen_ms: now,
                    })
                })?;
            }
            let session = Session::new(role);
            (s.live.entry(key.to_owned()).or_default()).push((conn.clone(), session.clone()));
            Ok(Live {
                phones: Arc::clone(self),
                key: key.to_owned(),
                conn: conn.clone(),
                session,
            })
        })
    }

    /// The connection ended, and with it what it asked for that has not started: Remove would no longer find it.
    fn left(&self, key: &str, conn: &Connection) {
        self.with(|s| {
            if let Some(v) = s.live.get_mut(key) {
                v.retain(|(c, session)| {
                    let other = c.stable_id() != conn.stable_id();
                    if !other {
                        session.end();
                    }
                    other
                });
                if v.is_empty() {
                    s.live.remove(key);
                }
            }
        });
        (self.emit)();
    }
}

/// A place among the live phones, given back however its connection ends.
struct Live {
    phones: Arc<Phones>,
    key: String,
    conn: Connection,
    session: Session,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.phones.left(&self.key, &self.conn);
        self.conn.close(0u32.into(), b"done");
    }
}

/// What a device that is not let in is told, in the words of what it says it is.
struct Words {
    name: &'static str,
    off: &'static str,
    version: &'static str,
    unknown: &'static str,
    code: &'static str,
    /// Starts with "Too many": the device keeps trying, as for a computer that is away (go/link.ts, computers.rs).
    full: &'static str,
}

impl Words {
    fn to(hello: &Hello) -> Words {
        match hello.role {
            Role::Phone => Words {
                name: "Phone",
                off: "Phone access is off on the computer.",
                version: "Nova on this computer and on your phone are different versions. Update Nova on the computer, then reload this page.",
                unknown: "This device is not paired with the computer any more. Scan a new code.",
                code: "That code was used or ran out. Show a new one on the computer.",
                full: "Too many phones are connected to this computer right now.",
            },
            Role::Computer => Words {
                name: "Computer",
                off: "That computer lets no device connect right now. Turn it on there in Settings, Phone and computers.",
                version: if hello.v > VERSION {
                    "That computer runs an older Nova than this one can talk to. Update Nova there."
                } else {
                    "That computer runs a newer Nova than this one can talk to. Update Nova here."
                },
                unknown: "That computer does not know this one any more. Make a new link there in Settings, Phone and computers.",
                code: "That link was used, ran out or is not for a computer. Make a new one there with Let a computer connect.",
                full: "Too many computers are connected to that one right now.",
            },
        }
    }
}

async fn accept(phones: Arc<Phones>, ep: Endpoint) {
    let mut greeting = futures_util::stream::FuturesUnordered::new();
    loop {
        tokio::select! {
            next = ep.accept(), if greeting.len() < 8 => {
                let Some(incoming) = next else { return };
                let phones = Arc::clone(&phones);
                greeting.push(async move {
                    let _ = timeout(HANDSHAKE, async {
                        let Ok(conn) = incoming.await else { return };
                        greet(phones, conn).await;
                    }).await;
                });
            }
            Some(()) = greeting.next(), if !greeting.is_empty() => {}
        }
    }
}

async fn greet(phones: Arc<Phones>, conn: Connection) {
    let key = hex(conn.remote_id().as_bytes());
    let Ok((mut send, mut recv)) = conn.accept_bi().await else {
        return;
    };
    let hello = match read(&mut recv, HELLO).await {
        Ok(Some(b)) => serde_json::from_slice::<Hello>(&b).ok(),
        _ => None,
    };
    let Some(hello) = hello else {
        return conn.close(400u32.into(), b"hello");
    };
    // A place among the windows first: a phone there is no room for does not spend the code.
    let place = phones.joined.clone().try_reserve_owned();
    let answer = match &place {
        Ok(_) => phones.admit(&key, &hello, &conn),
        Err(_) => Err(Words::to(&hello).full.into()),
    };
    let welcome = match &answer {
        Ok(_) => Welcome {
            v: VERSION,
            host: (phones.name)(),
            version: env!("CARGO_PKG_VERSION").into(),
            role: hello.role,
            refused: None,
        },
        Err(why) => Welcome::refuse(why),
    };
    let told = match serde_json::to_vec(&welcome) {
        Ok(bytes) => matches!(
            timeout(HANDSHAKE, write(&mut send, &bytes)).await,
            Ok(Ok(()))
        ),
        Err(_) => false,
    };
    let (Ok(live), Ok(place)) = (answer, place) else {
        // Let the refusal arrive before the connection goes.
        let _ = send.finish();
        let _ = timeout(HANDSHAKE, send.stopped()).await;
        return conn.close(403u32.into(), b"refused");
    };
    if !told {
        return;
    }

    // What one device may have waiting here: its largest frame, a few times over.
    let (largest, waiting) = match live.session.role {
        Role::Phone => (TO_HOST, 16),
        Role::Computer => (COMPUTER, 2),
    };
    let (to_host, rx) = mpsc::channel::<String>(waiting);
    let (line, mut to_phone) = Line::new(live.session.clone());
    (phones.emit)();
    place.send(Phone { rx, line });
    tokio::spawn(async move {
        let reads = async {
            while let Ok(Some(b)) = read(&mut recv, largest).await {
                let Ok(text) = String::from_utf8(b) else {
                    break;
                };
                if to_host.send(text).await.is_err() {
                    break;
                }
            }
        };
        let writes = async {
            while let Some((text, _place)) = to_phone.recv().await {
                match timeout(take(text.len()), write(&mut send, text.as_bytes())).await {
                    Ok(Ok(())) => {}
                    _ => break,
                }
            }
        };
        // Either half ending ends the phone's window: dropping `to_host` is its end of input. The window ending ends
        // both, whatever calls still hold the way back.
        tokio::select! { _ = reads => {}, _ = writes => {}, () = to_host.closed() => {} }
        drop(live);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_remote::iroh::{endpoint::presets, EndpointAddr, RelayMode, TransportAddr};
    use seq_remote::Link;

    /// An endpoint on this machine alone: no relay, no lookup.
    async fn local(seed: u8, serve: bool) -> Endpoint {
        let b = Endpoint::builder(presets::Minimal)
            .secret_key(SecretKey::from_bytes(&[seed; 32]))
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap();
        let b = if serve {
            b.alpns(vec![seq_remote::ALPN.to_vec()])
        } else {
            b
        };
        b.bind().await.unwrap()
    }

    struct Bench {
        phones: Arc<Phones>,
        joined: mpsc::Receiver<Phone>,
        host: EndpointAddr,
        dir: tempfile::TempDir,
    }

    fn phones(dir: &std::path::Path, ep: Endpoint) -> (Arc<Phones>, mpsc::Receiver<Phone>) {
        Phones::new(
            dir.join("phone.json"),
            Box::new(|| "studio".into()),
            Box::new(move || {
                let ep = ep.clone();
                Box::pin(async move { Ok(ep) })
            }),
            Box::new(|| {}),
        )
    }

    async fn bench() -> Bench {
        let ep = local(1, true).await;
        let host = EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().into_iter().map(TransportAddr::Ip),
        );
        let dir = tempfile::tempdir().unwrap();
        let (phones, joined) = phones(dir.path(), ep);
        phones.set(true).await.unwrap();
        Bench {
            phones,
            joined,
            host,
            dir,
        }
    }

    impl Bench {
        /// A code, as `open_code` makes it, without waiting for a relay there is none of.
        fn code(&self) -> String {
            self.phones.with(|s| s.codes.open([6; SECRET], now_ms()));
            hex(&[6; SECRET])
        }

        async fn dial(&self, ep: &Endpoint, pair: Option<String>) -> Result<Link, String> {
            let hello = Hello {
                v: VERSION,
                name: "Pocket".into(),
                pair,
                ..Hello::default()
            };
            seq_remote::dial(ep, self.host.clone(), &hello).await
        }
    }

    fn device_key(ep: &Endpoint) -> String {
        hex(ep.id().as_bytes())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_pairs_one_phone_which_then_needs_no_code() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        assert!(b.dial(&phone, None).await.is_err(), "a stranger");
        let code = b.code();
        let mut link = b.dial(&phone, Some(code.clone())).await.unwrap();
        assert_eq!(link.welcome.host, "studio");

        // Requests and replies cross.
        let mut window = b.joined.recv().await.unwrap();
        write(&mut link.send, b"ask").await.unwrap();
        assert_eq!(window.rx.recv().await.unwrap(), "ask");
        assert!(window.line.send("reply".into()).await);
        assert_eq!(read(&mut link.recv, 100).await.unwrap().unwrap(), b"reply");

        let other = local(3, false).await;
        assert!(
            b.dial(&other, Some(code)).await.is_err(),
            "the code is spent"
        );
        link.conn.close(0u32.into(), b"");
        assert!(window.rx.recv().await.is_none(), "its window ends with it");
        b.dial(&phone, None).await.unwrap();

        // And after the computer restarts.
        let (again, _rx) = phones(b.dir.path(), local(1, true).await);
        let devices = &again.status()["devices"];
        assert_eq!(devices[0]["key"], json!(device_key(&phone)));
        assert_eq!(devices[0]["name"], "Pocket");
        assert_eq!(again.status()["on"], true);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn forgetting_a_phone_cuts_it_off_and_keeps_it_out() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let mut window = b.joined.recv().await.unwrap();
        b.phones
            .call("phone.forget", &json!({"key": device_key(&phone)}))
            .await
            .unwrap();
        assert!(
            window.line.session.ended(),
            "what it asked for no longer runs"
        );
        link.conn.closed().await;
        assert!(window.rx.recv().await.is_none());
        let why = b.dial(&phone, None).await.err().unwrap();
        assert!(why.contains("not paired"), "{why}");
    }

    /// A phone on a bad network connects again and again before the computer has missed its old connections. It always
    /// gets back in, and never takes the place of another phone.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_that_keeps_reconnecting_replaces_its_own_oldest_connection() {
        let mut b = bench().await;
        assert!(!b.phones.paired());
        let other = local(3, false).await;
        let _other = b.dial(&other, Some(b.code())).await.unwrap();
        let theirs = b.joined.recv().await.unwrap();
        assert!(b.phones.paired(), "a question can wait for it");
        let phone = local(2, false).await;
        let mut links = vec![b.dial(&phone, Some(b.code())).await.unwrap()];
        let mut windows = vec![b.joined.recv().await.unwrap()];
        for _ in 0..MAX_LIVE + 2 {
            links.push(b.dial(&phone, None).await.unwrap());
            windows.push(b.joined.recv().await.unwrap());
        }
        assert!(windows[0].line.session.ended(), "the oldest made room");
        assert!(!windows.last().unwrap().line.session.ended());
        assert!(
            !theirs.line.session.ended(),
            "another phone keeps its place"
        );
        let third = local(4, false).await;
        let why = b.dial(&third, Some(b.code())).await.err().unwrap();
        assert!(why.contains("Too many phones"), "{why}");
        b.phones
            .call("phone.set", &json!({"on": false}))
            .await
            .unwrap();
        assert!(!b.phones.paired(), "with access off no phone comes back");
    }

    /// What a device may do is what the person here made the code for. Nothing it says changes that, then or later.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_never_becomes_a_computer() {
        let mut b = bench().await;
        let says = |role, pair| Hello {
            v: VERSION,
            role,
            name: "Pocket".into(),
            pair,
        };
        let phone = local(2, false).await;
        let code = |status: Value| {
            let link = status["code"]["link"].as_str().unwrap().to_owned();
            hex(&link.parse::<Ticket>().unwrap().secret)
        };
        let host = b.host.clone();
        let dial = |hello: Hello| {
            let (phone, host) = (&phone, host.clone());
            async move { seq_remote::dial(phone, host, &hello).await }
        };

        // A phone's code used by something that says it is a computer, and the other way round: neither is let in, and
        // the code is still there for the one it was made for.
        let made = b.phones.call("phone.code", &Value::Null).await.unwrap();
        assert_eq!(made["code"]["role"], "phone");
        let for_phone = code(made);
        let why = dial(says(Role::Computer, Some(for_phone.clone())))
            .await
            .err()
            .unwrap();
        assert!(why.contains("not for a computer"), "{why}");
        dial(says(Role::Phone, Some(for_phone))).await.unwrap();
        let window = b.joined.recv().await.unwrap();
        assert!(!window.line.session.may("terminal.open", &json!({})));
        assert!(!window.line.session.may("settings", &json!({})));

        // Known as a phone, it says it is a computer, alone and with a code for one.
        assert!(dial(says(Role::Computer, None)).await.is_err());
        let ask = json!({"role":"computer"});
        let made = b.phones.call("phone.code", &ask).await.unwrap();
        let link = made["code"]["link"].as_str().unwrap();
        assert!(
            link.starts_with("nova-computer#"),
            "no address a browser opens"
        );
        let for_computer = code(made.clone());
        assert!(dial(says(Role::Computer, Some(for_computer.clone())))
            .await
            .is_err());
        assert_eq!(b.phones.status()["devices"][0]["role"], "phone");
        assert_eq!(b.phones.status()["devices"].as_array().unwrap().len(), 1);

        // Another device: the computer's code never makes a phone, and does make a computer.
        let other = local(3, false).await;
        let hello = says(Role::Phone, Some(for_computer.clone()));
        assert!(seq_remote::dial(&other, b.host.clone(), &hello)
            .await
            .is_err());
        let hello = says(Role::Computer, Some(for_computer));
        let link = seq_remote::dial(&other, b.host.clone(), &hello)
            .await
            .unwrap();
        assert_eq!(link.welcome.role, Role::Computer);
        let window = b.joined.recv().await.unwrap();
        assert!(window.line.session.may("terminal.open", &json!({})));
        for wrong in [json!("owner"), json!(1)] {
            let asked = b.phones.call("phone.code", &json!({ "role": wrong })).await;
            assert!(asked.is_err());
        }

        // And after a restart, from the file.
        let (again, _rx) = phones(b.dir.path(), local(1, true).await);
        assert_eq!(again.status()["devices"][0]["role"], "phone");
        assert_eq!(again.status()["devices"][1]["role"], "computer");
    }

    #[test]
    fn a_device_saved_before_there_were_roles_is_a_phone() {
        let old = r#"{"on":true,"devices":[{"key":"k","name":"Pocket","added_ms":1,"seen_ms":1}]}"#;
        let saved: Saved = serde_json::from_str(old).unwrap();
        assert_eq!(saved.devices[0].role, Role::Phone);
        let grand = old.replace(r#""key""#, r#""role":"owner","key""#);
        assert!(
            serde_json::from_str::<Saved>(&grand).is_err(),
            "pairs nobody"
        );
    }

    /// A computer that is removed while its calls and keystrokes wait: none of them runs.
    #[test]
    fn a_removed_computers_waiting_calls_do_not_run() {
        let (_dir, api) = crate::engine::test_api();
        let computer = Session::new(Role::Computer);
        let run = || computer.run(&api, "settings", Value::Null, |_| Ok(json!(1)));
        assert_eq!(run().unwrap(), 1);
        computer.end();
        assert_eq!(run().unwrap_err(), ELSEWHERE);

        let (prints, _output) = mpsc::channel(8);
        let terminals = crate::terminal::Terminals::start(api.clone(), prints).unwrap();
        let (tx, mut rx) = mpsc::channel(8);
        let mut ask = |device| {
            let p = json!({"id":"t"});
            (terminals.submit(1, "terminal.close".into(), p, tx.clone(), device)).unwrap();
            rx.blocking_recv().unwrap()
        };
        assert_eq!(ask(Some(computer))["error"]["message"], ELSEWHERE);
        assert_eq!(
            ask(Some(Session::new(Role::Computer)))["result"],
            Value::Null
        );
        assert!(ask(None)["error"].is_null(), "control");
    }

    /// Each name a computer may not call is a name the bridge answers: a rename there would open it unseen.
    #[test]
    fn what_a_computer_may_not_call_exists() {
        let sources = [
            include_str!("rpc.rs"),
            include_str!("engine.rs"),
            include_str!("preview.rs"),
        ]
        .concat();
        let answered = |name: &str| sources.contains(&format!("\"{name}\""));
        assert!(!answered("accounts_connect_somehow"), "control");
        for name in HERE_ONLY.iter().filter(|n| !n.ends_with('.')) {
            assert!(answered(name), "{name}");
        }
        let computer = Session::new(Role::Computer);
        for open in [
            "home",
            "terminal.write",
            "settings.save",
            "answer",
            "preview.run",
            "files",
        ] {
            assert!(computer.may(open, &Value::Null), "{open}");
        }
        assert!(!computer.may("host.anything", &Value::Null));
    }

    /// The phone says hello again at the moment it is removed: whichever comes first, it is not left connected.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_phone_removed_while_it_says_hello_is_not_left_connected() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let key = device_key(&phone);
        for _ in 0..20 {
            let first = b.dial(&phone, Some(b.code())).await.unwrap();
            first.conn.close(0u32.into(), b"");
            let mut old = b.joined.recv().await.unwrap();
            assert!(old.rx.recv().await.is_none());
            let forget = json!({ "key": key });
            let (_, forgot) =
                tokio::join!(b.dial(&phone, None), b.phones.call("phone.forget", &forget));
            forgot.unwrap();
            assert!(!b.phones.with(|s| s.live.contains_key(&key)));
            while let Ok(w) = b.joined.try_recv() {
                assert!(w.line.session.ended());
            }
        }
    }

    /// Turned off while the app is still starting to listen after a restart: it does not listen.
    #[tokio::test(flavor = "multi_thread")]
    async fn off_wins_over_a_start_still_under_way() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("phone.json");
        std::fs::write(&file, r#"{"on":true}"#).unwrap();
        let ep = local(1, true).await;
        let (began, go) = (
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(tokio::sync::Notify::new()),
        );
        let (b, g) = (began.clone(), go.clone());
        let (phones, _rx) = Phones::new(
            file,
            Box::new(String::new),
            Box::new(move || {
                let (ep, b, g) = (ep.clone(), b.clone(), g.clone());
                Box::pin(async move {
                    b.notify_one();
                    g.notified().await;
                    Ok(ep)
                })
            }),
            Box::new(|| {}),
        );
        let start = tokio::spawn({
            let phones = phones.clone();
            async move { phones.resume().await }
        });
        began.notified().await;
        let off = tokio::spawn(phones.call("phone.set", &json!({"on": false})));
        tokio::time::sleep(Duration::from_millis(50)).await;
        go.notify_one();
        start.await.unwrap();
        let status = off.await.unwrap().unwrap();
        assert_eq!(
            (&status["on"], &status["listening"]),
            (&json!(false), &json!(false))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_on_that_cannot_be_kept_does_not_listen() {
        let dir = tempfile::tempdir().unwrap();
        let (phones, _rx) = phones(&dir.path().join("gone"), local(1, true).await);
        assert!(phones
            .call("phone.set", &json!({"on": true}))
            .await
            .is_err());
        assert_eq!(phones.status()["listening"], false);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_closed_while_it_is_made_never_opens() {
        let b = bench().await;
        let making = b.phones.call("phone.code", &Value::Null);
        let closed = b.phones.call("phone.code_close", &Value::Null).await;
        assert_eq!(closed.unwrap()["code"], Value::Null);
        assert_eq!(making.await.unwrap()["code"], Value::Null);
        assert!(!b.phones.with(|s| s.codes.is_open(now_ms())));
        // Control: one nobody closes is shown.
        let shown = b.phones.call("phone.code", &Value::Null).await.unwrap();
        assert!(shown["code"]["link"].as_str().unwrap().starts_with(PAGE));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_code_goes_with_the_window_that_asked_for_it() {
        let b = bench().await;
        b.phones.call("phone.code", &Value::Null).await.unwrap();
        let first = b.phones.turn();
        b.phones.call("phone.code", &Value::Null).await.unwrap();
        b.phones.close_turn(first);
        assert!(b.phones.status()["code"].is_object(), "another window's");
        b.phones.close_turn(b.phones.turn());
        assert_eq!(b.phones.status()["code"], Value::Null);
    }

    /// A phone that dropped and is then removed: what it asked for while connected does not run any more.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_dropped_phone_leaves_no_right_behind() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let mut window = b.joined.recv().await.unwrap();
        link.conn.close(0u32.into(), b"");
        assert!(window.rx.recv().await.is_none());
        for _ in 0..100 {
            if window.line.session.ended() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(window.line.session.ended());
        assert!(b.phones.with(|s| s.live.is_empty()));
    }

    /// The host lets go of a phone that missed events while a call of its is under way and the phone says nothing.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_window_the_host_ends_ends_the_connection_and_its_calls() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let window = b.joined.recv().await.unwrap();
        let under_way = window.line.clone();
        drop(window);
        assert!(under_way.session.ended());
        timeout(Duration::from_secs(5), link.conn.closed())
            .await
            .unwrap();
        assert!(b.phones.with(|s| s.live.is_empty()));
    }

    /// A greeting cut short after the phone was let in gives its place back.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_greeting_cut_short_gives_its_place_back() {
        let b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let hello = Hello {
            v: VERSION,
            ..Hello::default()
        };
        let before = b
            .phones
            .with(|s| s.live.values().map(Vec::len).sum::<usize>());
        let live = b.phones.admit(&device_key(&phone), &hello, &link.conn);
        assert!(live.is_ok());
        drop(live);
        let after = b
            .phones
            .with(|s| s.live.values().map(Vec::len).sum::<usize>());
        assert_eq!(after, before);
    }

    /// The code on screen is the code that works: a phone that knows its way in does not hide it, and its use does.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_code_on_screen_is_the_code_that_works() {
        let b = bench().await;
        let (one, two) = (local(2, false).await, local(3, false).await);
        let first = b.dial(&one, Some(b.code())).await.unwrap();
        first.conn.close(0u32.into(), b"");
        let shown = b.phones.call("phone.code", &Value::Null).await.unwrap();
        let link = shown["code"]["link"].as_str().unwrap().to_owned();
        b.dial(&one, None).await.unwrap();
        assert_eq!(b.phones.status()["code"]["link"], json!(link));
        let ticket: Ticket = link.split('#').nth(1).unwrap().parse().unwrap();
        b.dial(&two, Some(hex(&ticket.secret))).await.unwrap();
        assert_eq!(b.phones.status()["code"], Value::Null);
    }

    /// A phone that stops taking frames holds a bounded number of bytes, and letting go of one makes room again.
    #[tokio::test]
    async fn a_slow_phone_holds_a_bounded_number_of_bytes() {
        let (phone, mut taken) = Line::new(Session::default());
        assert!(!phone.send("x".repeat(REPLY + 1)).await, "over the limit");
        assert!(phone.send("x".repeat(REPLY)).await);
        let soon = Duration::from_millis(50);
        assert!(timeout(soon, phone.send("y".into())).await.is_err());
        drop(taken.recv().await);
        assert!(timeout(soon, phone.send("y".into())).await.unwrap());
        let waits = phone.send("z".repeat(REPLY));
        let (sent, ()) = tokio::join!(waits, async { drop(taken) });
        assert!(!sent, "a phone that left ends the wait");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn turning_it_off_ends_every_phone_and_stops_listening() {
        let mut b = bench().await;
        let phone = local(2, false).await;
        let link = b.dial(&phone, Some(b.code())).await.unwrap();
        let mut window = b.joined.recv().await.unwrap();
        let status = b
            .phones
            .call("phone.set", &json!({"on": false}))
            .await
            .unwrap();
        assert_eq!(
            (&status["on"], &status["listening"]),
            (&json!(false), &json!(false))
        );
        assert_eq!(
            status["devices"].as_array().unwrap().len(),
            1,
            "still known"
        );
        link.conn.closed().await;
        assert!(window.rx.recv().await.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_wire_version_is_told_what_to_do() {
        let b = bench().await;
        let hello = Hello {
            v: VERSION + 1,
            pair: Some(b.code()),
            ..Hello::default()
        };
        let phone = local(2, false).await;
        let why = seq_remote::dial(&phone, b.host.clone(), &hello)
            .await
            .err()
            .unwrap();
        assert!(why.contains("Update Nova"), "{why}");
        assert!(b.phones.status()["devices"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_damaged_file_pairs_nobody() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("phone.json"), "{\"on\":true,\"devices\":[{").unwrap();
        let (p, _rx) = Phones::new(
            dir.path().join("phone.json"),
            Box::new(String::new),
            Box::new(|| Box::pin(async { Err("unused".into()) })),
            Box::new(|| {}),
        );
        assert_eq!(
            (&p.status()["on"], &p.status()["devices"]),
            (&json!(false), &json!([]))
        );
    }

    /// The list a phone may call holds nothing that reads a secret, changes an account, a setting or a connector, pairs
    /// a device, opens a terminal or stops the host.
    #[test]
    fn a_phone_cannot_reach_settings_accounts_or_pairing() {
        for word in [
            "account", "sign", "setting", "connect", "mcp", "plugin", "skill", "terminal", "phone",
            "device", "host.", "pair", "provider", "env", "key", "install", "update", "file",
            "mode",
        ] {
            let hit = (CALLS.iter()).find(|(c, _)| c.contains(word) && *c != "models");
            assert_eq!(hit, None, "{word}");
        }
        assert!(may("home", &Value::Null), "control");
        assert!(!may("settings", &Value::Null));
    }

    #[test]
    fn a_phone_names_a_thread_and_gives_only_what_the_call_takes() {
        let yes = |m: &str, p: Value| assert!(may(m, &p), "{m} {p}");
        let no = |m: &str, p: Value| assert!(!may(m, &p), "{m} {p}");
        yes("changes", json!({"thread":"4"}));
        no("changes", json!({}));
        no("changes", json!({"thread":""}));
        no("changes", json!({"thread":"4","project":"C:/secret"}));
        no("changes", json!(["4"]));
        no("artifact", json!({"id":3}));

        let old = json!({"thread_id":"4","text":"go","model":"m","effort":"","worktree":false});
        let new = json!({"project":"/p","machine":"local","text":"go","model":"m","effort":"","worktree":true});
        yes("send", old.clone());
        yes("send", new.clone());
        let with = |base: &Value, k: &str, v: Value| {
            let mut p = base.clone();
            p[k] = v;
            p
        };
        for base in [&old, &new] {
            no(
                "send",
                with(base, "permission_mode", json!("bypassPermissions")),
            );
            no("send", with(base, "project_remote", json!("host/path")));
            no("send", with(base, "mentions", json!([{"id": 1}])));
            no("send", with(base, "machine", json!("another")));
        }
        no("send", with(&old, "project", json!("/p")));
        no("send", with(&old, "worktree", json!(true)));
        no("send", with(&old, "thread_id", json!("nonsense")));
        no("send", with(&old, "thread_id", Value::Null));
    }

    #[test]
    fn a_phone_starts_threads_only_in_a_project_of_this_computer() {
        let (_dir, api) = crate::engine::test_api();
        (api.store.lock().unwrap())
            .add_project("p", "Site", "/site")
            .unwrap();
        let session = Session::default();
        let send = |path: &str| {
            session.run(&api, "send", json!({"project":path,"text":"go"}), |_| {
                Ok(json!("5"))
            })
        };
        assert!(send("/etc").unwrap_err().contains("Add that project"));
        assert_eq!(send("/site").unwrap(), "5");
        session.end();
        assert_eq!(
            send("/site").unwrap_err(),
            ELSEWHERE,
            "removed while it waited"
        );
    }

    #[test]
    fn a_phone_reads_a_thread_in_pages_the_link_can_carry() {
        let (_dir, api) = crate::engine::test_api();
        let read = |sizes: &[usize], limit: i64| {
            let messages: Vec<_> = (sizes.iter().enumerate())
                .map(|(id, n)| json!({"id":id,"body":"x".repeat(*n)}))
                .collect();
            let out = Session::default()
                .run(&api, "detail", json!({"thread":"1","limit":limit}), |p| {
                    assert!(p["limit"].as_i64().unwrap() <= PAGE_ROWS + 1);
                    Ok(json!({ "messages": messages }))
                })
                .unwrap();
            let ids: Vec<_> = (out["messages"].as_array().unwrap().iter())
                .map(|m| m["id"].as_u64().unwrap())
                .collect();
            (ids, out["earlier"] == true)
        };
        assert_eq!(read(&[5, 5, 5], 60), (vec![0, 1, 2], false));
        assert_eq!(
            read(&[5, 5, 5], 3),
            (vec![0, 1, 2], false),
            "exactly a page"
        );
        assert_eq!(read(&[5, 5, 5], 2), (vec![1, 2], true));
        let mb = 1024 * 1024;
        assert_eq!(read(&[mb, 3 * mb, mb / 2], 9000), (vec![1, 2], true));
        assert_eq!(
            read(&[5, 5 * mb], 60),
            (vec![1], true),
            "never an empty page"
        );
        assert_eq!(read(&[], 60), (vec![], false));
    }

    #[test]
    fn a_reply_too_long_for_the_link_is_that_calls_error() {
        let phone = Session::default();
        let big = phone.frame(json!({"jsonrpc":"2.0","id":7,"result":"x".repeat(REPLY)}));
        let big: Value = serde_json::from_str(&big).unwrap();
        assert_eq!(big["id"], 7);
        assert!(big["error"]["message"]
            .as_str()
            .unwrap()
            .contains("too long"));
        assert_eq!(phone.frame(json!({"id":7})), r#"{"id":7}"#);
    }

    #[test]
    fn a_phone_is_not_told_the_accounts() {
        let (_dir, api) = crate::engine::test_api();
        let all = json!({"providers":[],"configured":["claude"],"defaults":{},"accounts":[{"label":"work"}]});
        let out = Session::default().run(&api, "models", json!({}), |_| Ok(all));
        assert_eq!(
            out.unwrap(),
            json!({"providers":[],"configured":["claude"],"defaults":{}})
        );
        let limit = |provider: &str, label: &str| {
            json!({"provider":provider,"account_id":"9f","account_label":label,
            "plan":"Pro","windows":[{"id":"w"}],"email":label})
        };
        let all = json!({"summary":{"d7":{"tokens":4},"accounts":[{"label":"me@example.invalid"}]},
            "meters":[{"label":"me@example.invalid"}],
            "limits":[limit("claude", "me@example.invalid"), limit("codex", "me@example.invalid"), limit("claude", "work@example.invalid")]});
        let out = Session::default().run(&api, "usage", json!({}), |_| Ok(all));
        let out = out.unwrap();
        assert!(!out.to_string().contains("example.invalid"), "{out}");
        assert_eq!(out["summary"]["d7"]["tokens"], 4);
        let labels: Vec<_> = (out["limits"].as_array().unwrap().iter())
            .map(|l| l["account_label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["Account 1", "", "Account 2"]);
        assert_eq!(out["limits"][1]["windows"][0]["id"], "w");
    }

    #[test]
    fn a_phone_hears_the_open_thread_and_no_terminal_code_or_other_stream() {
        assert!(hears("thread://event", Some(4), &[4]));
        assert!(!hears("thread://event", Some(5), &[4]));
        assert!(!hears("thread://event", None, &[4]));
        assert!(hears("thread://done", None, &[]));
        for topic in [
            "terminal://data",
            "connect://invite",
            "phone://changed",
            "settings://changed",
        ] {
            assert!(!hears(topic, None, &[4]), "{topic}");
        }
    }
}
