//! The person's other computers, seen from this one: the list of them, and the windows onto them.
//!
//! In plain words: a link pasted once lets this computer in there (phone.rs is that end). From then on a local window
//! asks for one of them by its key, and this module dials it and passes frames both ways, unchanged. It reads none of
//! them and keeps none: a thread, a file or a terminal of that computer is only ever in the window that shows it.
//!
//! `computers.json` holds each one's address and name, nothing secret. This computer's own key for the link is in the
//! OS credential store.
use crate::phone::{keep, take, PairError, Phones};
use crate::Socket;
use futures_util::{SinkExt, Stream, StreamExt};
use seq_remote::iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl};
use seq_remote::ticket::{hex, unhex};
use seq_remote::wire::{read, write, Back, Hello, Role, COMPUTER, VERSION};
use seq_remote::{dial, Link, Ticket, ALPN, UNREACHABLE};
use seq_shell::{e, R};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{oneshot, watch, Semaphore},
    time::{sleep, timeout},
};
use tokio_tungstenite::tungstenite::{Error, Message};

const MAX_KNOWN: usize = 32;
/// Windows onto other computers, open at once.
const MAX_WINDOWS: usize = 8;
/// The waits between tries, as on the phone page (desktop/go/link.ts).
const BACKOFF: [u64; 6] = [0, 1000, 2000, 5000, 10_000, 20_000];
/// How long a look at whether a computer answers may take, and how long its answer is good for.
const LOOK: Duration = Duration::from_secs(8);
const FRESH: Duration = Duration::from_secs(20);

const GONE: &str = "This computer is not in your list any more. Connect to it again in Settings.";

pub(crate) fn address(host: EndpointId, relay: Option<RelayUrl>) -> EndpointAddr {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("NOVA_CAPTURE_PORTS") {
        let port = std::fs::read_to_string(PathBuf::from(dir).join(hex(host.as_bytes())))
            .ok()
            .and_then(|p| p.parse::<u16>().ok());
        let addr = EndpointAddr::new(host);
        return match port {
            Some(port) => addr.with_ip_addr(([127, 0, 0, 1], port).into()),
            None => addr,
        };
    }
    seq_remote::ticket::address(host, relay)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    key: String,
    /// Where it was when it was added. Its key finds it after a move.
    relay: Option<String>,
    name: String,
    added_ms: i64,
    // A new pairing of the same key must never revive an old window.
    #[serde(skip, default = "lifetime")]
    removed: watch::Sender<bool>,
}

fn lifetime() -> watch::Sender<bool> {
    watch::channel(false).0
}

impl Known {
    fn address(&self) -> R<EndpointAddr> {
        let id = unhex::<32>(&self.key).and_then(|b| EndpointId::from_bytes(&b).ok());
        let relay = (self.relay.as_ref()).and_then(|r| r.parse::<RelayUrl>().ok());
        Ok(address(
            id.ok_or("That computer's address is damaged.")?,
            relay,
        ))
    }
}

/// What the last try at a computer found.
struct Seen {
    at: Instant,
    /// Unknown while the first look is under way.
    online: Option<bool>,
    version: String,
}

#[derive(Default)]
struct State {
    known: Vec<Known>,
    seen: HashMap<String, Seen>,
    joining: Option<Joining>,
    error: Option<String>,
}

struct Joining {
    key: String,
    name: String,
    digits: String,
    confirm: Option<oneshot::Sender<()>>,
    _cancel: oneshot::Sender<()>,
}

pub struct Computers {
    file: PathBuf,
    phones: Arc<Phones>,
    emit: Box<dyn Fn() + Send + Sync>,
    state: Mutex<State>,
    windows: Semaphore,
    wake: watch::Sender<()>,
}

/// Why a computer could not be reached: it may answer later, or it said no.
#[derive(Debug)]
enum No {
    Away(String),
    Refused(String),
}

impl No {
    fn why(self) -> String {
        match self {
            No::Away(why) | No::Refused(why) => why,
        }
    }
}

/// How the time on one open link ended.
enum Over {
    Window,
    Link,
    Forgotten,
}

pub(crate) fn named(name: &str) -> String {
    (name.trim().chars())
        .filter(|c| !c.is_control())
        .take(40)
        .collect()
}

impl Computers {
    pub fn new(file: PathBuf, phones: Arc<Phones>, emit: Box<dyn Fn() + Send + Sync>) -> Arc<Self> {
        // A file that does not parse knows of no computer.
        let known = (std::fs::read(&file).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let out = Arc::new(Computers {
            file,
            phones: phones.clone(),
            emit,
            state: Mutex::new(State {
                known,
                ..State::default()
            }),
            windows: Semaphore::new(MAX_WINDOWS),
            wake: watch::channel(()).0,
        });
        phones.attach(&out);
        let _ = out.reconcile();
        out
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Change the list: on disk first, as phone.rs does.
    fn save<T>(&self, f: impl FnOnce(&mut Vec<Known>) -> R<T>) -> R<T> {
        let out = self.with(|s| {
            let mut next = s.known.clone();
            let out = f(&mut next)?;
            keep(&self.file, &next)?;
            s.known = next;
            Ok::<_, String>(out)
        })?;
        (self.emit)();
        Ok(out)
    }

    fn known(&self, key: &str) -> Option<Known> {
        self.with(|s| s.known.iter().find(|k| k.key == key).cloned())
    }

    async fn endpoint(&self) -> R<Endpoint> {
        self.phones
            .endpoint()
            .ok_or_else(|| "Device access is off.".into())
    }

    // phone.json authorizes both directions. computers.json keeps local names and addresses only.
    pub(crate) fn reconcile(&self) -> R<()> {
        let result = self.with(|s| {
            let devices = self.phones.computers();
            s.known.retain(|k| {
                if devices.iter().any(|d| d.key == k.key) {
                    return true;
                }
                k.removed.send_replace(true);
                s.seen.remove(&k.key);
                false
            });
            for device in devices {
                if !s.known.iter().any(|k| k.key == device.key) {
                    s.known.push(Known {
                        key: device.key,
                        name: device.name,
                        relay: device.relay,
                        added_ms: device.added_ms,
                        removed: lifetime(),
                    });
                }
            }
            keep(&self.file, &s.known)
        });
        (self.emit)();
        result
    }

    /// Answer a `computers.*` command. `own` is this computer's own address, so it is never added to itself.
    pub async fn call(self: Arc<Self>, method: String, p: Value, own: Option<String>) -> R<Value> {
        let s = |k: &str| p[k].as_str().ok_or_else(|| format!("Missing {k}"));
        match method.as_str() {
            "computers.devices" => {
                if p["check"] == true {
                    self.look();
                }
                return Ok(self.devices());
            }
            "computers.list" => {
                if p["check"] == true {
                    self.look();
                }
            }
            "computers.add" => self.add(s("link")?, own).await?,
            "computers.confirm" => {
                let key = s("key")?;
                let digits = s("digits")?;
                let tx = self
                    .with(|st| {
                        st.joining
                            .as_mut()
                            .filter(|j| j.key == key && j.digits == digits)
                            .and_then(|j| j.confirm.take())
                    })
                    .ok_or("Those digits do not match. Check the other computer.")?;
                tx.send(()).map_err(|_| GONE)?;
            }
            "computers.cancel" => {
                self.with(|s| s.joining = None);
                (self.emit)();
            }
            "computers.forget" => {
                self.phones.remove(s("key")?).await?;
            }
            "computers.rename" => {
                let (key, name) = (s("key")?, named(s("name")?));
                if name.is_empty() {
                    return Err("Give it a name.".into());
                }
                self.save(|all| {
                    let one = all.iter_mut().find(|k| k.key == key).ok_or(GONE)?;
                    one.name = name;
                    Ok(())
                })?;
            }
            _ => return Err("Unknown command".into()),
        }
        Ok(self.status())
    }

    fn devices(&self) -> Value {
        let local = self.phones.status();
        let remote = self.status();
        let mut rows = vec![
            json!({"key":self.phones.address(),"name":self.phones.name(),"kind":"computer","state":"This computer","waiting":false,"reason":null,"seen_ms":null}),
        ];
        let mut merge = |item: &Value, waiting: bool| {
            let key = &item["key"];
            let saved = remote["computers"]
                .as_array()
                .and_then(|v| v.iter().find(|d| d["key"] == *key));
            let name = saved.map(|s| &s["name"]).unwrap_or(&item["name"]);
            let online = saved.map(|v| &v["online"]).unwrap_or(&item["online"]);
            let (state, reason) = if item["unsaved"] == true {
                (
                    "Removed this one",
                    Some("Access ended. Keep Nova open while the change is saved.".to_string()),
                )
            } else if waiting || online.is_null() {
                ("Connecting", None)
            } else if *online != true && item["online"] != true {
                (
                    "Offline",
                    Some(PairError::NoAnswer(name.as_str().unwrap_or("That device")).sentence()),
                )
            } else if saved
                .and_then(|s| s["version"].as_str())
                .is_some_and(|v| !v.is_empty() && v != env!("CARGO_PKG_VERSION"))
            {
                (
                    "Needs update",
                    Some("Update Nova on the older computer.".into()),
                )
            } else {
                ("Online", None)
            };
            rows.retain(|r| r["key"] != *key);
            rows.push(json!({"key":key,"kind":item["role"].as_str().unwrap_or("computer"),"name":name,"state":state,"reason":reason,"waiting":waiting,"digits":item["digits"],"seen_ms":item["seen_ms"],"by":item["by"]}));
        };
        for row in local["devices"].as_array().into_iter().flatten() {
            merge(row, false);
        }
        for row in local["pending"].as_array().into_iter().flatten() {
            merge(row, true);
        }
        if remote["joining"].is_object() {
            merge(&remote["joining"], true);
        }
        json!({"devices":rows,"error":remote["error"]})
    }

    fn status(&self) -> Value {
        self.with(|s| {
            let rows = s.known.iter().map(|k| {
                let seen = s.seen.get(&k.key);
                json!({"key":k.key,"name":k.name,"added_ms":k.added_ms,
                    "online":seen.and_then(|s| s.online),"version":seen.map(|s| &s.version)})
            });
            json!({"computers":rows.collect::<Vec<_>>(),"version":env!("CARGO_PKG_VERSION"),
                 "joining":s.joining.as_ref().map(|j|json!({"name":j.name,"key":j.key,"digits":j.digits,"confirmed":j.confirm.is_none()})),
                 "error":s.error})
        })
    }

    fn saw(&self, key: &str, online: bool, version: Option<&str>) {
        let news = self.with(|s| {
            let seen = s.seen.entry(key.to_owned()).or_insert(Seen {
                at: Instant::now(),
                online: None,
                version: String::new(),
            });
            seen.at = Instant::now();
            if let Some(v) = version {
                v.clone_into(&mut seen.version);
            }
            seen.online.replace(online) != Some(online)
        });
        if news {
            (self.emit)();
        }
    }

    /// Ask each computer not heard of lately whether it answers. A bare connection says so: it opens no window there.
    pub(crate) fn recheck(self: &Arc<Self>) {
        self.with(|s| s.seen.clear());
        self.wake.send_replace(());
        self.look();
        (self.emit)();
    }
    fn look(self: &Arc<Self>) {
        let due: Vec<Known> = self.with(|s| {
            let State { known, seen, .. } = s;
            (known.iter())
                .filter(|k| {
                    let fresh = |s: &Seen| s.at.elapsed() < FRESH;
                    if seen.get(&k.key).is_some_and(fresh) {
                        return false;
                    }
                    // Marked now, so a second list in the meantime starts no second look.
                    let last = seen.remove(&k.key);
                    seen.insert(
                        k.key.clone(),
                        Seen {
                            at: Instant::now(),
                            online: last.as_ref().and_then(|l| l.online),
                            version: last.map(|l| l.version).unwrap_or_default(),
                        },
                    );
                    true
                })
                .cloned()
                .collect()
        });
        for k in due {
            let this = Arc::clone(self);
            tokio::spawn(async move {
                let found = async {
                    let conn =
                        (this.endpoint().await?.connect(k.address()?, ALPN).await).map_err(e)?;
                    conn.close(0u32.into(), b"look");
                    Ok::<_, String>(())
                };
                let online = matches!(timeout(LOOK, found).await, Ok(Ok(())));
                this.saw(&k.key, online, None);
            });
        }
    }

    async fn reach(&self, to: EndpointAddr, pair: Option<String>) -> Result<Link, No> {
        let ep = self.endpoint().await.map_err(No::Away)?;
        let hello = Hello {
            v: VERSION,
            role: Role::Computer,
            name: self.phones.name(),
            back: Some(Back {
                key: hex(ep.id().as_bytes()),
                relay: ep.addr().relay_urls().next().map(ToString::to_string),
            }),
            pair,
            ..Default::default()
        };
        dial(&ep, to, &hello).await.map_err(|why| {
            if why == UNREACHABLE {
                No::Away(PairError::NoAnswer("That computer").sentence())
            } else if why.starts_with("Too many") {
                No::Away(why)
            } else {
                No::Refused(why)
            }
        })
    }

    async fn add(self: &Arc<Self>, link: &str, own: Option<String>) -> R<()> {
        if !link.trim().starts_with("https://go.trysequence.app/#") {
            return Err(PairError::InvalidLink.sentence());
        }
        let ticket: Ticket = link
            .parse()
            .map_err(|_| PairError::InvalidLink.sentence())?;
        let key = hex(ticket.host.as_bytes());
        self.phones.set(true).await?;
        if own.as_ref() == Some(&key) || self.phones.address().as_ref() == Some(&key) {
            return Err(PairError::OwnLink.sentence());
        }
        let before = self.known(&key);
        if before.is_none() && self.with(|s| s.known.len() >= MAX_KNOWN) {
            return Err("Nova knows 32 computers. Remove one first.".into());
        }
        let to = address(ticket.host, ticket.relay.clone());
        let mut link = self
            .reach(to.clone(), Some(hex(&ticket.secret)))
            .await
            .map_err(No::why)?;
        let digits = link.digits.clone().ok_or(GONE)?;
        let (tx, rx) = oneshot::channel();
        let (cancel, cancelled) = oneshot::channel();
        let name = named(&link.welcome.host);
        let generation = self.phones.generation();
        self.with(|s| -> R<()> {
            if s.joining.is_some() {
                return Err("Finish the other connection first.".into());
            }
            s.error = None;
            s.joining = Some(Joining {
                key: key.clone(),
                name: name.clone(),
                digits: digits.clone(),
                confirm: Some(tx),
                _cancel: cancel,
            });
            Ok(())
        })?;
        (self.emit)();
        let this = self.clone();
        tokio::spawn(async move {
            // Closing the send half cancels the pending request on the host.
            let _sending = link.send;
            let decision = async {
                // A substituted link can name a host which sends Welcome without anyone pressing Allow.
                // Never admit its key here until a local person has compared the displays.
                let welcome = async {
                    match seq_remote::finish(&mut link.recv, Role::Computer).await {
                        Err(why) if why == UNREACHABLE => {
                            let mut tries = 0;
                            loop {
                                sleep(Duration::from_millis(BACKOFF[tries])).await;
                                match this.reach(to.clone(), None).await {
                                    Ok(again) => break Ok(again.welcome),
                                    Err(No::Refused(why)) => break Err(why),
                                    Err(No::Away(_)) => tries = (tries + 1).min(BACKOFF.len() - 1),
                                }
                            }
                        }
                        answer => answer,
                    }
                };
                let (_, welcome) = tokio::try_join!(
                    async { rx.await.map_err(|_| "Connection cancelled.".to_owned()) },
                    welcome
                )?;
                if welcome.client.as_deref() != Some(&key) {
                    return Err(GONE.to_owned());
                }
                let current = this.with(|s| {
                    s.joining
                        .as_ref()
                        .is_some_and(|j| j.key == key && j.digits == digits)
                });
                if !current {
                    return Err(GONE.to_owned());
                }
                this.phones.reverse(
                    &key,
                    &name,
                    ticket.relay.map(|r| r.to_string()),
                    generation,
                    welcome.binding.ok_or(GONE)?,
                )?;
                if let Some(roster) = welcome.roster {
                    this.phones.merge(&key, roster)?;
                }
                this.saw(&key, true, Some(&welcome.version));
                Ok(())
            };
            let outcome = tokio::select! {
                biased;
                _ = cancelled => Err("Connection cancelled.".into()),
                result = timeout(Duration::from_secs(610), decision) => result
                    .unwrap_or_else(|_| Err(PairError::TimedOut(&name).sentence())),
            };
            link.conn.close(0u32.into(), b"done");
            this.with(|s| {
                if s.joining
                    .take_if(|j| j.key == key && j.digits == digits)
                    .is_some()
                {
                    s.error = outcome.err();
                }
            });
            (this.emit)();
        });
        Ok(())
    }

    /// One window onto one computer, until the window goes, the computer says no or the person forgets it. The link is
    /// dialled again whenever it drops. What was on its way then is lost, never sent again: the window hears `away`
    /// and ends those calls itself.
    pub async fn window(self: Arc<Self>, ws: Socket, key: String) {
        let (mut out, mut asks) = ws.split();
        let Ok(_place) = self.windows.try_acquire() else {
            return refuse(out, "Too many windows onto other computers are open.").await;
        };
        let Some(known) = self.known(&key) else {
            return refuse(out, GONE).await;
        };
        let mut removed = known.removed.subscribe();
        let mut wake = self.wake.subscribe();
        let mut tries = 0;
        loop {
            let to = match known.address() {
                Ok(to) => to,
                Err(why) => return refuse(out, &why).await,
            };
            let tried = tokio::select! {
                tried = self.reach(to, None) => tried,
                _ = wake.changed() => { tries=0; continue; }
                () = closed(&mut asks) => return,
                _ = removed.wait_for(|gone| *gone) => break,
            };
            let why = match tried {
                Ok(link) => {
                    tries = 0;
                    self.saw(&key, true, Some(&link.welcome.version));
                    let conn = link.conn.clone();
                    let hello = json!({"at":"online","version":link.welcome.version});
                    let over = if say(&mut out, hello).await {
                        tokio::select! {
                            over = pass(link, &mut out, &mut asks) => over,
                            _ = removed.wait_for(|gone| *gone) => Over::Forgotten,
                        }
                    } else {
                        Over::Window
                    };
                    conn.close(0u32.into(), b"done");
                    match over {
                        Over::Window => return,
                        Over::Forgotten => break,
                        Over::Link => "The connection dropped.".to_owned(),
                    }
                }
                Err(No::Refused(why)) => return refuse(out, &why).await,
                Err(No::Away(why)) => why,
            };
            self.saw(&key, false, None);
            if !say(&mut out, json!({"at":"away","why":why})).await {
                return;
            }
            let wait = BACKOFF[tries.min(BACKOFF.len() - 1)];
            tries += 1;
            tokio::select! {
                () = sleep(Duration::from_millis(wait)) => {}
                _ = wake.changed() => tries=0,
                () = closed(&mut asks) => return,
                _ = removed.wait_for(|gone| *gone) => break,
            }
        }
        refuse(
            out,
            "That computer does not know this one any more. Make a new link there.",
        )
        .await;
    }
}

type Out = futures_util::stream::SplitSink<Socket, Message>;

/// Tell the window about the link itself. It is no JSON-RPC, so nothing the other computer sends means the same to it.
async fn say(out: &mut Out, link: Value) -> bool {
    deliver(out, json!({ "link": link }).to_string()).await
}

async fn deliver(out: &mut Out, text: String) -> bool {
    let frame = out.send(Message::Text(text.into()));
    matches!(timeout(take(0), frame).await, Ok(Ok(())))
}

async fn refuse(mut out: Out, why: &str) {
    if say(&mut out, json!({"at":"refused","why":why})).await {
        let _ = timeout(take(0), out.close()).await;
    }
}

/// Read a window that has no link until it goes. What it asks for meanwhile goes nowhere.
async fn closed(asks: &mut (impl Stream<Item = Result<Message, Error>> + Unpin)) {
    while let Some(Ok(frame)) = asks.next().await {
        if frame.is_close() {
            return;
        }
    }
}

/// Pass frames both ways, one at a time each way, so a slow end holds one frame here and the rest waits where it is.
/// Neither way waits for the other.
async fn pass(
    mut link: Link,
    out: &mut Out,
    asks: &mut (impl Stream<Item = Result<Message, Error>> + Unpin),
) -> Over {
    let up = async {
        while let Some(Ok(frame)) = asks.next().await {
            let Message::Text(text) = frame else {
                if frame.is_close() {
                    break;
                }
                continue;
            };
            let sent = timeout(take(text.len()), write(&mut link.send, text.as_bytes())).await;
            if !matches!(sent, Ok(Ok(()))) {
                return Over::Link;
            }
        }
        Over::Window
    };
    let down = async {
        while let Ok(Some(body)) = read(&mut link.recv, COMPUTER).await {
            let Ok(text) = String::from_utf8(body) else {
                break;
            };
            // Only this engine authors link status. A remote frame is never link news.
            if serde_json::from_str::<Value>(&text).is_ok_and(|v| v.get("link").is_some()) {
                continue;
            }
            if !deliver(out, text).await {
                return Over::Window;
            }
        }
        Over::Link
    };
    tokio::select! { over = up => over, over = down => over }
}
