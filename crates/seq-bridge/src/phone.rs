//! Phone access: the person's phone or browser reaches this computer's threads, end to end encrypted, with no server to
//! set up (crates/seq-remote). A paired phone is one more window of the persistent host (host.rs) that may make only
//! the calls in [`CALLS`] and hears only the events in [`hears`].
//!
//! Off until the person turns it on. Then one endpoint listens under a key of its own, kept in the OS credential store.
//! `phone.json` in the data folder holds the switch and the paired devices' public keys, nothing secret.
use futures_util::StreamExt;
use seq_remote::iroh::{endpoint::Connection, Endpoint, SecretKey};
use seq_remote::pairing::Pairing;
use seq_remote::ticket::{hex, SECRET};
use seq_remote::wire::{read, write, Hello, Welcome, HELLO, TO_HOST, VERSION};
use seq_remote::Ticket;
use seq_shell::{e, R};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::timeout};

/// Where the phone page is served. The code travels in the fragment, which is never sent to it.
pub const PAGE: &str = "https://naidx0.github.io/nova/";
const LABEL: &str = "phone-access";
/// Devices one computer remembers, and phones connected at once. The host keeps window places for the desktop.
const MAX_DEVICES: usize = 16;
pub const MAX_LIVE: usize = 4;
const HANDSHAKE: Duration = Duration::from_secs(10);
/// A phone on a slow relay gets this long to take a frame before its connection is dropped.
const TAKE: Duration = Duration::from_secs(30);

/// What a phone may ask for: read threads and usage, drive a thread, answer a question. Never settings, accounts,
/// credentials, connectors, pairing, terminals or this computer's other files.
pub const CALLS: &[&str] = &[
    "access",
    "action",
    "answer",
    "archived_threads",
    "artifact",
    "changes",
    "detail",
    "home",
    "machine_models",
    "machines",
    "models",
    "owner_models",
    "restore_thread",
    "runs",
    "search",
    "send",
    "stop",
    "stopChild",
    "thread",
    "thread_mark_seen",
    "turnChanges",
    "usage",
    "watch_threads",
];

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
    codes: Pairing,
    code: Option<(String, i64)>,
    listening: Option<Listening>,
    live: HashMap<String, Vec<Connection>>,
    last_error: Option<String>,
}

struct Listening {
    ep: Endpoint,
    task: tokio::task::JoinHandle<()>,
}

/// One paired phone, connected. `window` in host.rs reads requests from `rx` and writes frames to `tx`.
pub struct Phone {
    pub rx: mpsc::Receiver<String>,
    pub tx: mpsc::Sender<String>,
}

type Bind = Box<dyn Fn() -> futures_util::future::BoxFuture<'static, R<Endpoint>> + Send + Sync>;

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

/// The app's endpoint: its key from the OS credential store, made on first use.
pub fn app_bind() -> Bind {
    Box::new(|| {
        Box::pin(async {
            let key = tokio::task::spawn_blocking(|| -> R<[u8; 32]> {
                if let Some(k) = seq_vault::load(LABEL).map_err(e)? {
                    return Ok(k);
                }
                let mut k = [0; 32];
                getrandom::fill(&mut k).map_err(e)?;
                seq_vault::store(LABEL, &k).map_err(e)?;
                Ok(k)
            })
            .await
            .map_err(e)??;
            seq_remote::host(SecretKey::from_bytes(&key))
                .bind()
                .await
                .map_err(e)
        })
    })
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
        let (joined, rx) = mpsc::channel(MAX_LIVE);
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
        if self.with(|s| s.saved.on) {
            let _ = self.listen().await;
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Change what is saved: on disk first, so a device is never forgotten only in memory.
    fn save(&self, f: impl FnOnce(&mut Saved)) -> R<()> {
        self.with(|s| {
            let mut next = s.saved.clone();
            f(&mut next);
            let tmp = self.file.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec(&next).map_err(e)?).map_err(e)?;
            std::fs::rename(&tmp, &self.file).map_err(e)?;
            s.saved = next;
            Ok(())
        })
    }

    pub async fn call(self: &Arc<Self>, method: &str, p: &Value) -> R<Value> {
        match method {
            "phone.status" => {}
            "phone.set" => {
                let on = p["on"].as_bool().ok_or("Missing on")?;
                self.set(on).await?;
            }
            "phone.code" => {
                self.set(true).await?;
                self.open_code().await?;
            }
            "phone.code_close" => self.with(|s| {
                s.codes.close();
                s.code = None;
            }),
            "phone.forget" => self.forget(p["key"].as_str().ok_or("Missing key")?)?,
            _ => return Err("Unknown command".into()),
        }
        Ok(self.status())
    }

    fn status(&self) -> Value {
        let now = now_ms();
        self.with(|s| {
            if !s.codes.is_open(now) {
                s.code = None;
            }
            let devices: Vec<_> = (s.saved.devices.iter())
                .map(|d| {
                    json!({"key":d.key,"name":d.name,"added_ms":d.added_ms,"seen_ms":d.seen_ms,
                        "online":s.live.contains_key(&d.key)})
                })
                .collect();
            json!({
                "on": s.saved.on,
                "listening": s.listening.is_some(),
                "error": s.last_error,
                "devices": devices,
                "code": s.code.as_ref().map(|(link, until)| json!({
                    "link": link,
                    "until_ms": until,
                })),
            })
        })
    }

    async fn set(self: &Arc<Self>, on: bool) -> R<()> {
        let _turn = self.switch.lock().await;
        if on {
            self.listen().await?;
            if !self.with(|s| s.saved.on) {
                self.save(|s| s.on = true)?;
            }
        } else {
            self.save(|s| s.on = false)?;
            let was = self.with(|s| {
                s.codes.close();
                s.code = None;
                s.last_error = None;
                s.live.clear();
                s.listening.take()
            });
            if let Some(l) = was {
                l.task.abort();
                l.ep.close().await;
            }
        }
        (self.emit)();
        Ok(())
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

    async fn open_code(&self) -> R<()> {
        let ep = self
            .with(|s| s.listening.as_ref().map(|l| l.ep.clone()))
            .ok_or("Phone access is off")?;
        // The relay makes the first dial quick. Without one the phone looks the key up.
        let _ = timeout(HANDSHAKE, ep.online()).await;
        let mut secret = [0; SECRET];
        getrandom::fill(&mut secret).map_err(e)?;
        let ticket = Ticket {
            host: ep.id(),
            relay: ep.addr().relay_urls().next().cloned(),
            secret,
        };
        self.with(|s| {
            let until = s.codes.open(secret, now_ms());
            s.code = Some((format!("{PAGE}#{ticket}"), until));
        });
        Ok(())
    }

    fn forget(&self, key: &str) -> R<()> {
        self.save(|s| s.devices.retain(|d| d.key != key))?;
        for conn in self.with(|s| s.live.remove(key)).unwrap_or_default() {
            conn.close(403u32.into(), b"forgotten");
        }
        (self.emit)();
        Ok(())
    }

    /// Whether this key may come in: paired before, or holding the open code now.
    fn admit(&self, key: &str, hello: &Hello) -> R<()> {
        let now = now_ms();
        if hello.v != VERSION {
            return Err("Nova on this computer and on your phone are different versions. Update Nova on the computer, then reload this page.".into());
        }
        let known = self.with(|s| s.saved.devices.iter().any(|d| d.key == key));
        if known {
            return self.save(|s| {
                for d in s.devices.iter_mut().filter(|d| d.key == key) {
                    d.seen_ms = now;
                }
            });
        }
        let Some(said) = &hello.pair else {
            return Err(
                "This device is not paired with the computer any more. Scan a new code.".into(),
            );
        };
        if self.with(|s| s.saved.devices.len()) >= MAX_DEVICES {
            return Err("The computer has 16 paired devices. Remove one there first.".into());
        }
        if !self.with(|s| s.codes.redeem(said, now)) {
            return Err("That code was used or ran out. Show a new one on the computer.".into());
        }
        let name: String = hello
            .name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        self.save(|s| {
            s.devices.push(Device {
                key: key.to_owned(),
                name: if name.is_empty() {
                    "Phone".into()
                } else {
                    name
                },
                added_ms: now,
                seen_ms: now,
            })
        })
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
    let mut answer = phones.admit(&key, &hello);
    // Reserve the window before saying welcome.
    let place = phones
        .joined
        .clone()
        .try_reserve_owned()
        .ok()
        .filter(|_| phones.with(|s| s.live.values().map(Vec::len).sum::<usize>() < MAX_LIVE));
    if answer.is_ok() && place.is_none() {
        answer = Err("Too many phones are connected to this computer right now.".into());
    }
    let welcome = match &answer {
        Ok(()) => Welcome {
            v: VERSION,
            host: (phones.name)(),
            version: env!("CARGO_PKG_VERSION").into(),
            refused: None,
        },
        Err(why) => Welcome::refuse(why),
    };
    let Ok(bytes) = serde_json::to_vec(&welcome) else {
        return;
    };
    if write(&mut send, &bytes).await.is_err() {
        return;
    }
    let (Ok(()), Some(place)) = (answer, place) else {
        // Let the refusal arrive before the connection goes.
        let _ = send.finish();
        let _ = send.stopped().await;
        return conn.close(403u32.into(), b"refused");
    };

    let (to_host, rx) = mpsc::channel::<String>(16);
    let (tx, mut to_phone) = mpsc::channel::<String>(64);
    phones.with(|s| {
        s.live.entry(key.clone()).or_default().push(conn.clone());
        // The code that let this phone in is spent.
        s.code = None;
    });
    (phones.emit)();
    place.send(Phone { rx, tx });
    let id = conn.stable_id();
    tokio::spawn(async move {
        let reads = async {
            while let Ok(Some(b)) = read(&mut recv, TO_HOST).await {
                let Ok(text) = String::from_utf8(b) else {
                    break;
                };
                if to_host.send(text).await.is_err() {
                    break;
                }
            }
        };
        let writes = async {
            while let Some(text) = to_phone.recv().await {
                match timeout(TAKE, write(&mut send, text.as_bytes())).await {
                    Ok(Ok(())) => {}
                    _ => break,
                }
            }
        };
        // Either half ending ends the phone's window: dropping `to_host` is its end of input.
        tokio::select! { _ = reads => {}, _ = writes => {} }
        conn.close(0u32.into(), b"done");
        phones.with(|s| {
            if let Some(v) = s.live.get_mut(&key) {
                v.retain(|c| c.stable_id() != id);
                if v.is_empty() {
                    s.live.remove(&key);
                }
            }
        });
        (phones.emit)();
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
        window.tx.send("reply".into()).await.unwrap();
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
        link.conn.closed().await;
        assert!(window.rx.recv().await.is_none());
        let why = b.dial(&phone, None).await.err().unwrap();
        assert!(why.contains("not paired"), "{why}");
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
            name: String::new(),
            pair: Some(b.code()),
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
            "device", "host.", "pair", "provider", "env", "key", "install", "update", "read",
            "file",
        ] {
            let hit = CALLS.iter().find(|c| {
                c.contains(word)
                    && !matches!(
                        **c,
                        "thread"
                            | "watch_threads"
                            | "archived_threads"
                            | "restore_thread"
                            | "thread_mark_seen"
                    )
            });
            assert_eq!(hit, None, "{word}");
        }
        assert!(CALLS.contains(&"send"), "control");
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
