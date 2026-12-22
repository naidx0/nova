//! Two and three whole hosts in one process, each with its own store, linked over iroh on this machine alone: no relay
//! and no lookup but the one the test fills in.
use crate::{
    boot::Booted,
    computers::Computers,
    host::Host,
    phone::{tests::HERE_ONLY, Phone, Phones, ELSEWHERE, MAX_LIVE},
    room_tests::start,
    terminal::Terminals,
};
use futures_util::{SinkExt, StreamExt};
use seq_remote::iroh::{
    address_lookup::memory::MemoryLookup, endpoint::presets, Endpoint, EndpointAddr, RelayMode,
    SecretKey, TransportAddr,
};
use seq_remote::wire::{read, write, Hello, Role, COMPUTER, TO_CLIENT, TO_HOST, VERSION};
use seq_remote::{Link, Ticket};
use seq_shell::{peers::net::MemNetwork, Api, R};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{net::TcpStream, sync::mpsc, time::timeout};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};
use tokio_tungstenite::WebSocketStream;

const SOON: Duration = Duration::from_secs(20);
const BEARER: &str = "Bearer test";

async fn endpoint(seed: u8, book: &MemoryLookup, serves: bool) -> Endpoint {
    let b = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&[seed; 32]))
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .address_lookup(book.clone());
    let b = if serves {
        b.alpns(vec![seq_remote::ALPN.to_vec()])
    } else {
        b
    };
    let ep = b.bind().await.unwrap();
    if serves {
        book.add_endpoint_info(EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets().into_iter().map(TransportAddr::Ip),
        ));
    }
    ep
}

async fn phones(
    dir: &Path,
    seed: u8,
    name: &'static str,
    book: &MemoryLookup,
) -> (Arc<Phones>, mpsc::Receiver<Phone>) {
    let book = book.clone();
    Phones::new(
        dir.join("phone.json"),
        Box::new(move || name.into()),
        Box::new(move || {
            let book = book.clone();
            Box::pin(async move { Ok(endpoint(seed, &book, true).await) })
        }),
        Box::new(|| {}),
    )
}

async fn link_for(phones: &Arc<Phones>) -> String {
    let asked = phones.call("phone.code", &json!({})).await;
    let status = asked.unwrap();
    status["code"]["link"].as_str().unwrap().to_owned()
}

/// One computer: everything `host::run` starts, in a folder and on endpoints of its own.
struct Side {
    port: u16,
    api: Arc<Api>,
    phones: Arc<Phones>,
    /// What its terminals print.
    prints: mpsc::Sender<Value>,
    dir: tempfile::TempDir,
}

async fn side(seed: u8, name: &'static str, book: &MemoryLookup) -> Side {
    side_with_loss(seed, name, book, 0).await
}

async fn side_with_loss(seed: u8, name: &'static str, book: &MemoryLookup, loss: usize) -> Side {
    let dir = tempfile::tempdir().unwrap();
    let at = dir.path().to_owned();
    let app: Booted =
        tokio::task::spawn_blocking(move || start(&at, &MemNetwork::new(), Arc::default(), name))
            .await
            .unwrap();
    let listener = crate::listen().await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (mut phones, joined) = phones(dir.path(), seed, name, book).await;
    if loss > 0 {
        crate::phone::tests::lose_replies(&mut phones, loss);
    }
    let computers = Computers::new(phones.clone(), Box::new(|| {}));
    let (prints, mut output) = mpsc::channel(128);
    let out = Side {
        port,
        api: app.api.clone(),
        phones: phones.clone(),
        prints: prints.clone(),
        dir,
    };
    tokio::spawn(async move {
        let terminals = Terminals::start(app.api.clone(), prints).unwrap();
        let hello = json!({ "name": name });
        let host = Host {
            app: &app,
            terminals: &terminals,
            phones: &phones,
            computers: &computers,
            hello: &hello,
        };
        host.serve(&listener, BEARER, &mut output, joined).await
    });
    out
}

impl Side {
    async fn open(&self, path: &str) -> Win {
        Win::open(self.port, path, BEARER).await.unwrap()
    }

    /// Let `self` into `other` with a link, and give the key it is known by.
    async fn add(&self, other: &Side) -> String {
        let link = link_for(&other.phones).await;
        let ticket: Ticket = link.parse().unwrap();
        let mut desk = self.open("/").await;
        allow(&mut desk, &other.phones, link).await;
        seq_remote::ticket::hex(ticket.host.as_bytes())
    }

    fn thread(&self, title: &str) -> i64 {
        (self.api.store.lock().unwrap())
            .create_thread(title, "codex", None)
            .unwrap()
    }
}

/// A desktop window's socket.
struct Win {
    ws: WebSocketStream<TcpStream>,
    ids: u64,
    events: Vec<Value>,
    links: Vec<Value>,
}

impl Win {
    async fn open(port: u16, path: &str, bearer: &str) -> Result<Win, String> {
        let mut req = format!("ws://127.0.0.1:{port}{path}")
            .into_client_request()
            .unwrap();
        (req.headers_mut()).insert("authorization", bearer.parse().unwrap());
        let tcp = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (ws, _) =
            (tokio_tungstenite::client_async(req, tcp).await).map_err(|e| e.to_string())?;
        Ok(Win {
            ws,
            ids: 0,
            events: vec![],
            links: vec![],
        })
    }

    /// The next reply, with events and link news put aside. `None` once the host closed the window.
    async fn next(&mut self) -> Option<Value> {
        let frame = timeout(SOON, self.ws.next())
            .await
            .expect("a frame in time")?
            .ok()?;
        let Message::Text(text) = frame else {
            return None;
        };
        let mut v: Value = serde_json::from_str(&text).unwrap();
        if v["method"] == "event" {
            self.events.push(v["params"].take());
        } else if v["link"].is_object() {
            self.links.push(v["link"].take());
        } else {
            return Some(v);
        }
        Some(Value::Null)
    }

    /// News of the link that says `at`.
    async fn link(&mut self, at: &str) -> Value {
        loop {
            if let Some(i) = self.links.iter().position(|l| l["at"] == at) {
                return self.links.drain(..=i).next_back().unwrap();
            }
            assert!(self.next().await.is_some(), "closed before {at}");
        }
    }

    async fn event(&mut self, topic: &str) -> Value {
        loop {
            if let Some(i) = self.events.iter().position(|e| e["topic"] == topic) {
                return self.events.remove(i);
            }
            assert!(self.next().await.is_some(), "closed before {topic}");
        }
    }

    async fn ask(&mut self, method: &str, params: Value) -> u64 {
        self.ids += 1;
        let ask = json!({"jsonrpc":"2.0","id":self.ids,"method":method,"params":params});
        self.ws
            .send(Message::Text(ask.to_string().into()))
            .await
            .unwrap();
        self.ids
    }

    async fn call(&mut self, method: &str, params: Value) -> R<Value> {
        let id = self.ask(method, params).await;
        loop {
            let mut v = self.next().await.ok_or("closed")?;
            if v["id"] == id {
                return match v["error"]["message"].as_str() {
                    Some(why) => Err(why.into()),
                    None => Ok(v["result"].take()),
                };
            }
        }
    }

    async fn title(&mut self, thread: i64) -> String {
        let row = self
            .call("thread", json!({"thread":thread.to_string()}))
            .await;
        row.unwrap()["row"]["title"].as_str().unwrap().to_owned()
    }
}

async fn keys(side: &Side) -> Vec<String> {
    let mut window = side.open("/").await;
    let list = window.call("computers.list", json!({})).await.unwrap();
    let mut keys = list["computers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["key"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    keys.sort();
    keys
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_one_computer_revokes_both_directions_even_after_being_offline() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let ka = b.add(&a).await;
    let kb = b.phones.address().unwrap();
    assert_eq!(keys(&a).await, std::slice::from_ref(&kb));
    assert_eq!(keys(&b).await, std::slice::from_ref(&ka));
    b.phones
        .call("phone.set", &json!({"on":false}))
        .await
        .unwrap();
    a.phones
        .call("phone.forget", &json!({"key":kb}))
        .await
        .unwrap();
    assert!(keys(&a).await.is_empty());
    b.phones
        .call("phone.set", &json!({"on":true}))
        .await
        .unwrap();
    assert!(keys(&b).await.is_empty());
    b.open(&format!("/computer/{ka}"))
        .await
        .link("refused")
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn three_devices_share_a_list_and_a_removal_follows_the_chain() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "Aster", &book),
        side(2, "Birch", &book),
        side(3, "Cedar", &book)
    );
    let ka = b.add(&a).await;
    let kb = c.add(&b).await;
    let kc = c.phones.address().unwrap();
    for side in [&a, &b, &c] {
        let mut expected = vec![ka.clone(), kb.clone(), kc.clone()];
        expected.retain(|k| Some(k) != side.phones.address().as_ref());
        expected.sort();
        assert_eq!(keys(side).await, expected);
    }
    let list = a
        .open("/")
        .await
        .call("computers.devices", json!({}))
        .await
        .unwrap();
    assert_eq!(list["devices"].as_array().unwrap().len(), 3);
    assert!(list["devices"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["key"] == kc && d["by"] == kb));
    a.phones
        .call("phone.forget", &json!({"key":kb}))
        .await
        .unwrap();
    assert!(keys(&a).await.is_empty());
    assert!(!keys(&c).await.contains(&ka));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_phone_can_open_both_hosts_and_never_supplies_a_list() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    b.add(&a).await;
    let phone = endpoint(3, &book, false).await;
    let link = link_for(&a.phones).await;
    let first = raw(&a.phones, &phone, &link, Role::Phone).await.unwrap();
    assert_eq!(
        first.welcome.roster.unwrap()["computers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let hello = Hello {
        v: VERSION,
        role: Role::Phone,
        ..Default::default()
    };
    let host = b.phones.endpoint().unwrap().id();
    let second = seq_remote::dial(&phone, host.into(), &hello).await.unwrap();
    assert_eq!(second.welcome.role, Role::Phone);
    let key = seq_remote::ticket::hex(phone.id().as_bytes());
    assert!(b.phones.merge(&key, json!({"devices":[]})).is_err());
    a.phones.remove(&key).await.unwrap();
    assert!(seq_remote::dial(&phone, host.into(), &hello).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_network_change_bypasses_the_freshness_cache() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let key = b.add(&a).await;
    let mut win = b.open("/").await;
    a.phones.set(false).await.unwrap();
    let status = win
        .call("computers.list", json!({"check":true}))
        .await
        .unwrap();
    assert_eq!(status["computers"][0]["online"], true);
    b.phones.network_changed();
    let status = win.call("computers.list", json!({})).await.unwrap();
    assert_eq!(status["computers"][0]["key"], key);
    assert_ne!(status["computers"][0]["online"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_second_welcome_heals_when_the_network_returns() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(
        side_with_loss(1, "Aster", &book, 2),
        side(2, "Birch", &book)
    );
    let ka = b.add(&a).await;
    assert_eq!(keys(&b).await, [ka]);
    assert_eq!(keys(&a).await, [b.phones.address().unwrap()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_after_comparison_closes_the_hosts_card() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let link = link_for(&a.phones).await;
    let mut desk = b.open("/").await;
    let request = desk
        .call("computers.add", json!({"link":link}))
        .await
        .unwrap();
    desk.call("computers.confirm", request["joining"].clone())
        .await
        .unwrap();
    timeout(SOON, async {
        while a.phones.status()["pending"][0].is_null() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    desk.call("computers.cancel", json!({})).await.unwrap();
    timeout(Duration::from_secs(2), async {
        while !a.phones.status()["pending"][0].is_null() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(keys(&a).await.is_empty());
    assert!(keys(&b).await.is_empty());
}

async fn allow(here: &mut Win, there: &Arc<Phones>, link: String) -> Value {
    let joining = here
        .call("computers.add", json!({"link":link}))
        .await
        .unwrap();
    let request = timeout(SOON, async {
        loop {
            let status = there.call("phone.status", &json!({})).await.unwrap();
            if let Some(row) = status["pending"].get(0) {
                break row.clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(joining["joining"]["digits"], request["digits"]);
    let key = &joining["joining"]["key"];
    here.call(
        "computers.confirm",
        json!({"key":key,"digits":request["digits"]}),
    )
    .await
    .unwrap();
    there
        .call("phone.answer", &json!({"key":request["key"],"yes":true}))
        .await
        .unwrap();
    timeout(SOON, async {
        loop {
            let list = here.call("computers.list", json!({})).await.unwrap();
            assert!(list["error"].is_null(), "{}", list["error"]);
            if list["joining"].is_null()
                && list["computers"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|d| d["key"] == *key && d["online"] == true)
            {
                break list;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

async fn raw(phones: &Arc<Phones>, ep: &Endpoint, link: &str, role: Role) -> Result<Link, String> {
    let ticket: Ticket = link.parse().unwrap();
    let hello = Hello {
        v: VERSION,
        role,
        name: "Raw".into(),
        back: (role == Role::Computer).then_some(seq_remote::wire::Back { relay: None }),
        pair: Some(seq_remote::ticket::hex(&ticket.secret)),
        ..Default::default()
    };
    let mut link = seq_remote::dial(ep, ticket.host.into(), &hello).await?;
    crate::phone::tests::approve(phones, &mut link).await?;
    Ok(link)
}

#[tokio::test(flavor = "multi_thread")]
async fn two_computers_with_the_same_thread_ids_never_mix() {
    let book = MemoryLookup::new();
    let (here, birch, cedar) = tokio::join!(
        side(1, "Aster", &book),
        side(2, "Birch", &book),
        side(3, "Cedar", &book)
    );
    let id = here.thread("On Aster");
    assert_eq!(birch.thread("On Birch"), id);
    assert_eq!(cedar.thread("On Cedar"), id);
    let (b, c) = (here.add(&birch).await, here.add(&cedar).await);

    let mut desk = here.open("/").await;
    let list = desk.call("computers.list", json!({})).await.unwrap();
    let names: Vec<_> = (list["computers"].as_array().unwrap().iter())
        .map(|c| (c["name"].as_str().unwrap(), c["online"].as_bool()))
        .collect();
    assert_eq!(names, [("Birch", Some(true)), ("Cedar", Some(true))]);

    let mut on_b = here.open(&format!("/computer/{b}")).await;
    let mut on_c = here.open(&format!("/computer/{c}")).await;
    on_b.link("online").await;
    on_c.link("online").await;
    assert_eq!(on_b.title(id).await, "On Birch");
    assert_eq!(on_c.title(id).await, "On Cedar");
    assert_eq!(desk.title(id).await, "On Aster");

    // A change and what is heard of it stay with the computer it was made on.
    let rename = json!({"thread":id.to_string(),"action":{"Rename":"Birch only"}});
    on_b.call("action", rename).await.unwrap();
    birch
        .api
        .events
        .emit("probe://birch", json!({"thread_id":id}));
    on_b.event("probe://birch").await;
    assert_eq!(on_b.title(id).await, "Birch only");
    assert_eq!(on_c.title(id).await, "On Cedar");
    assert_eq!(desk.title(id).await, "On Aster");
    for win in [&on_c, &desk] {
        assert!(!win.events.iter().any(|e| e["topic"] == "probe://birch"));
    }

    // Nothing of the other computer is kept on this one but its address and name.
    let mut files = vec![here.dir.path().to_owned()];
    let mut read_some = 0;
    while let Some(at) = files.pop() {
        if at.is_dir() {
            files.extend(std::fs::read_dir(at).unwrap().map(|f| f.unwrap().path()));
        } else if let Ok(bytes) = std::fs::read(&at) {
            let has = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
            assert!(!has("Birch only") && !has("On Cedar"), "{}", at.display());
            read_some += usize::from(has("On Aster"));
        }
    }
    assert!(
        read_some > 0,
        "control: the scan reads this computer's store"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_does_what_a_window_there_does_but_for_what_is_only_done_there() {
    let book = MemoryLookup::new();
    let (here, birch) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let key = here.add(&birch).await;
    let path = format!("/computer/{key}");
    assert!(Win::open(here.port, &path, "Bearer other").await.is_err());
    let mut win = here.open(&path).await;
    win.link("online").await;

    for no in HERE_ONLY {
        let method = match *no {
            "host." => "host.stop",
            "phone." => "phone.status",
            "computers." => "computers.list",
            one => one,
        };
        let why = win.call(method, json!({})).await.unwrap_err();
        assert_eq!(why, ELSEWHERE, "{method}");
    }
    // A folder of this computer, its settings and a long paste: a phone gets none of them.
    let folder = birch.dir.path().join("Site");
    std::fs::create_dir(&folder).unwrap();
    let project = json!({"path":folder,"name":"Site"});
    win.call("project", project).await.unwrap();
    let long = json!({"padding":"x".repeat(3 * TO_HOST)});
    win.call("settings", long).await.unwrap();
    assert_eq!(
        win.call("watch_threads", json!({"threads":["0"]}))
            .await
            .unwrap_err(),
        "Invalid thread"
    );

    // Its terminals are heard here, as in a window there. A phone hears none.
    let phone = endpoint(9, &book, false).await;
    let code = link_for(&birch.phones).await;
    let mut phone = raw(&birch.phones, &phone, &code, Role::Phone)
        .await
        .unwrap();
    write(&mut phone.send, br#"{"id":1,"method":"home"}"#)
        .await
        .unwrap();
    let first = read(&mut phone.recv, TO_CLIENT).await.unwrap().unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&first).unwrap()["id"], 1);
    birch
        .prints
        .send(json!({"method":"event","params":{"topic":"terminal://data","payload":{"id":"t"}}}))
        .await
        .unwrap();
    birch.api.events.emit("usage://changed", Value::Null);
    win.event("terminal://data").await;
    let heard = read(&mut phone.recv, TO_CLIENT).await.unwrap().unwrap();
    let heard: Value = serde_json::from_slice(&heard).unwrap();
    assert_eq!(heard["params"]["topic"], "usage://changed");
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_computer_cuts_it_while_its_call_waits() {
    let book = MemoryLookup::new();
    let (here, birch) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let id = birch.thread("On Birch");
    let key = here.add(&birch).await;
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("online").await;
    let mut there = birch.open("/").await;
    let status = there.call("phone.status", json!({})).await.unwrap();
    let device = &status["devices"][0];
    assert_eq!(
        (&device["role"], &device["online"]),
        (&json!("computer"), &json!(true))
    );

    // Its call waits for the store while the person removes it.
    let (held, release) = (birch.api.clone(), std::sync::mpsc::channel::<()>());
    let (locked, ready) = std::sync::mpsc::channel();
    let hold = std::thread::spawn(move || {
        let _store = held.store.lock().unwrap();
        locked.send(()).unwrap();
        let _ = release.1.recv();
    });
    ready.recv().unwrap();
    let asked = win.ask("thread", json!({"thread":id.to_string()})).await;
    birch
        .phones
        .call("phone.forget", &json!({"key":device["key"]}))
        .await
        .unwrap();
    win.link("away").await;
    let refused = win.link("refused").await;
    assert!(refused["why"]
        .as_str()
        .unwrap()
        .contains("does not know this one"));
    release.0.send(()).unwrap();
    hold.join().unwrap();
    while let Some(v) = win.next().await {
        assert_ne!(v["id"], asked, "a reply after it was removed");
    }

    // Turning access off cuts one the same way, and the person here is told what to do.
    let key = here.add(&birch).await;
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("online").await;
    let off = birch.phones.call("phone.set", &json!({"on":false})).await;
    assert_eq!(off.unwrap()["listening"], false);
    win.link("away").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_forgotten_computer_closes_its_windows_here() {
    let book = MemoryLookup::new();
    let (here, birch) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let key = here.add(&birch).await;
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("online").await;
    let mut desk = here.open("/").await;
    let named = desk
        .call("computers.rename", json!({"key":key,"name":" Attic\n"}))
        .await;
    assert_eq!(named.unwrap()["computers"][0]["name"], "Attic");
    let left = desk.call("computers.forget", json!({"key":key})).await;
    assert_eq!(left.unwrap()["computers"], json!([]));
    win.link("refused").await;
    assert!(win.next().await.is_none(), "the window's socket ends");
    // Never one that was not added, nor this computer itself.
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("refused").await;
    let own = link_for(&here.phones).await;
    let why = desk
        .call("computers.add", json!({"link":own}))
        .await
        .unwrap_err();
    assert!(why.contains("for this computer"), "{why}");
    let why = desk
        .call("computers.add", json!({"link":"hello"}))
        .await
        .unwrap_err();
    assert_eq!(
        why,
        "That is not a link from Nova. Copy it again on the other computer."
    );
}

// Forget a computer when the list cannot be saved. Its window must still go away.
#[tokio::test(flavor = "multi_thread")]
async fn remote_policy_forget_cuts_the_outgoing_window_even_on_write_error() {
    let book = MemoryLookup::new();
    let (here, there) = tokio::join!(side(1, "Aster", &book), side(2, "Birch", &book));
    let key = here.add(&there).await;
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("online").await;
    let mut desk = here.open("/").await;
    std::fs::create_dir(here.dir.path().join("phone.tmp")).unwrap();
    assert!(desk
        .call("computers.forget", json!({"key":key}))
        .await
        .is_err());
    let list = desk.call("computers.list", json!({})).await.unwrap();
    assert_eq!(list["computers"].as_array().unwrap().len(), 0);
    win.link("refused").await;
}

/// The other end here is only the link, so the test sees every frame that arrives there.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_link_comes_back_and_never_sends_a_call_twice() {
    let book = MemoryLookup::new();
    let here = side(1, "Aster", &book).await;
    let dir = tempfile::tempdir().unwrap();
    let (there, mut joined) = phones(dir.path(), 2, "Birch", &book).await;
    let link = link_for(&there).await;
    let mut desk = here.open("/").await;
    let list = allow(&mut desk, &there, link).await;
    joined.recv().await.unwrap();
    let key = list["computers"][0]["key"].as_str().unwrap();
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("online").await;

    let mut one = joined.recv().await.unwrap();
    assert!(
        one.line
            .send(json!({"link":{"at":"refused","why":"spoof"}}).to_string())
            .await
    );
    assert!(
        one.line
            .send(json!({"id":999,"result":"control"}).to_string())
            .await
    );
    assert_eq!(win.next().await.unwrap()["result"], "control");
    win.ask("send", json!({"text":"once"})).await;
    assert!(one.rx.recv().await.unwrap().contains("once"));
    // The computer takes the call, and the link goes before it answers.
    drop(one);
    win.link("away").await;
    win.link("online").await;
    assert!(win.links.iter().all(|m| m["why"] != "spoof"));
    let mut two = joined.recv().await.unwrap();
    win.ask("send", json!({"text":"after"})).await;
    let first = two.rx.recv().await.unwrap();
    assert!(
        first.contains("after") && !first.contains("once"),
        "{first}"
    );
}

/// No room there is a wait, never an answer. What the window asks for in the meantime goes nowhere, then or later.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_computer_is_tried_again_and_nothing_asked_meanwhile_arrives() {
    let book = MemoryLookup::new();
    let here = side(1, "Aster", &book).await;
    let dir = tempfile::tempdir().unwrap();
    let (there, mut joined) = phones(dir.path(), 2, "Birch", &book).await;
    let link = link_for(&there).await;
    let mut desk = here.open("/").await;
    let list = allow(&mut desk, &there, link).await;
    let key = list["computers"][0]["key"].clone();
    drop(joined.recv().await.unwrap());
    let mut others = vec![];
    while others.len() < MAX_LIVE {
        let ep = endpoint(50 + others.len() as u8, &book, false).await;
        let code = link_for(&there).await;
        match raw(&there, &ep, &code, Role::Computer).await {
            Ok(link) => others.push((ep, link, joined.recv().await.unwrap())),
            // The connection that added this computer is not gone yet.
            Err(why) => assert!(why.starts_with("Too many computers"), "{why}"),
        }
    }
    let mut win = here
        .open(&format!("/computer/{}", key.as_str().unwrap()))
        .await;
    let away = win.link("away").await;
    assert!(away["why"].as_str().unwrap().starts_with("Too many"));
    win.ask("send", json!({"text":"lost"})).await;
    others.clear();
    win.link("online").await;
    let mut window = joined.recv().await.unwrap();
    win.ask("send", json!({"text":"kept"})).await;
    let first = window.rx.recv().await.unwrap();
    assert!(first.contains("kept"), "{first}");
}

/// One computer that stops reading holds up neither the window on the host's own screen nor a phone.
#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_computer_slows_nobody_else() {
    let book = MemoryLookup::new();
    let birch = side(2, "Birch", &book).await;
    let id = birch.thread("On Birch");
    let mut desk = birch.open("/").await;
    let (slow_ep, phone_ep) = (
        endpoint(8, &book, false).await,
        endpoint(9, &book, false).await,
    );
    let code = link_for(&birch.phones).await;
    let slow = raw(&birch.phones, &slow_ep, &code, Role::Computer)
        .await
        .unwrap();
    let code = link_for(&birch.phones).await;
    let mut phone = raw(&birch.phones, &phone_ep, &code, Role::Phone)
        .await
        .unwrap();

    // Output that does not deflate, several times what one computer may have waiting.
    let mut noise = vec![0u8; 32 * 1024];
    let mut sent = 0;
    let mut worst = Duration::ZERO;
    for turn in 0u64.. {
        for _ in 0..32 {
            getrandom::fill(&mut noise).unwrap();
            let data = seq_remote::ticket::hex(&noise);
            sent += data.len();
            let print = json!({"method":"event","params":{"topic":"terminal://data","payload":{"id":"t","data":data}}});
            birch.prints.send(print).await.unwrap();
        }
        let asked = Instant::now();
        assert_eq!(desk.title(id).await, "On Birch");
        // Its reply may overtake the output: it hears all of it too.
        for _ in 0..32 {
            desk.event("terminal://data").await;
        }
        let ask = json!({"id":turn,"method":"home"}).to_string();
        write(&mut phone.send, ask.as_bytes()).await.unwrap();
        let reply = timeout(SOON, read(&mut phone.recv, TO_CLIENT))
            .await
            .unwrap();
        let reply: Value = serde_json::from_slice(&reply.unwrap().unwrap()).unwrap();
        assert_eq!(reply["id"], turn);
        worst = worst.max(asked.elapsed());
        if sent > 3 * COMPUTER {
            break;
        }
    }
    assert!(worst < Duration::from_secs(5), "{worst:?}");
    drop(slow);
}

async fn repair(reverse: bool, case: u8) {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    if case == 2 {
        let c = side(3, "C", &book).await;
        a.add(&c).await;
        b.add(&c).await;
        let kc = c.phones.address().unwrap();
        assert_eq!(keys(&a).await.len(), 2);
        if reverse {
            a.add(&b).await;
        } else {
            b.add(&a).await;
        }
        // Each direct link to the introducer has its own binding.
        a.phones.remove(&kc).await.unwrap();
        assert!(keys(&a).await == [b.phones.address().unwrap()]);
        b.phones.remove(&kc).await.unwrap();
    } else {
        b.add(&a).await;
        // Lose just the leave message, as when the peer sleeps through Remove.
        a.phones.forget(&b.phones.address().unwrap()).unwrap();
        if case == 0 {
            b.add(&a).await;
        } else {
            a.add(&b).await;
        }
    }
    for (here, there) in [(&a, &b), (&b, &a)] {
        assert!(keys(here).await == [there.phones.address().unwrap()]);
        assert_eq!(here.phones.status()["devices"][0]["chain"], json!([]));
    }
    let (here, there) = if reverse { (&b, &a) } else { (&a, &b) };
    here.phones
        .remove(&there.phones.address().unwrap())
        .await
        .unwrap();
    for (here, there) in [(&a, &b), (&b, &a)] {
        assert!(keys(here).await.is_empty());
        let hello = Hello {
            v: VERSION,
            role: Role::Computer,
            ..Default::default()
        };
        let ep = here.phones.endpoint().unwrap();
        let host = there.phones.endpoint().unwrap().id();
        assert!(seq_remote::dial(&ep, host.into(), &hello)
            .await
            .err()
            .is_some_and(|why| why.contains("does not know")));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_stale_joiner_from_first() {
    repair(false, 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_stale_joiner_from_second() {
    repair(true, 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_stale_host_from_first() {
    repair(false, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_stale_host_from_second() {
    repair(true, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_introduced_from_first() {
    repair(false, 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn repair_introduced_from_second() {
    repair(true, 2).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_record_keeps_the_local_name_and_archives_old_lists() {
    let book = MemoryLookup::new();
    let a = side(1, "A", &book).await;
    let b = side(2, "B", &book).await;
    let key = b.add(&a).await;
    b.open("/")
        .await
        .call("computers.rename", json!({"key":key,"name":"Local"}))
        .await
        .unwrap();
    let dir = b.dir.path();
    let (again, _) = phones(dir, 2, "B", &book).await;
    assert_eq!(again.status()["devices"][0]["name"], "Local");
    assert!(!dir.join("computers.json").exists());
    let old = tempfile::tempdir().unwrap();
    for file in ["phone.json", "computers.json"] {
        std::fs::write(old.path().join(file), br#"{"on":true,"devices":[]}"#).unwrap();
    }
    let (clean, _) = phones(old.path(), 3, "C", &book).await;
    assert_eq!(clean.status()["on"], false);
    clean.set(true).await.unwrap();
    for file in ["phone.json", "computers.json"] {
        assert_eq!(
            std::fs::read(old.path().join(format!("{file}.bak"))).unwrap(),
            br#"{"on":true,"devices":[]}"#
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn incoming_removal_closes_a_window_even_when_saving_fails() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    c.add(&a).await;
    let kc = c.phones.address().unwrap();
    let mut win = b.open(&format!("/computer/{kc}")).await;
    win.link("online").await;
    std::fs::create_dir(b.dir.path().join("phone.tmp")).unwrap();
    let value: Value =
        serde_json::from_slice(&std::fs::read(b.dir.path().join("phone.json")).unwrap()).unwrap();
    let binding = &value["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["key"] == kc)
        .unwrap()["binding"];
    assert!(binding.is_string());
    assert!(b
        .phones
        .merge(&ka, json!({"retired":{(kc.clone()):binding}}))
        .is_err());
    assert_eq!(keys(&b).await.len(), 1);
    win.link("refused").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnect_does_not_wait_for_a_sleeping_computer() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    b.add(&a).await;
    let phone = endpoint(3, &book, false).await;
    let link = link_for(&a.phones).await;
    let first = raw(&a.phones, &phone, &link, Role::Phone).await.unwrap();
    first.conn.close(0u32.into(), b"done");
    b.phones.set(false).await.unwrap();
    let hello = Hello {
        v: VERSION,
        ..Default::default()
    };
    let host = a.phones.endpoint().unwrap().id();
    timeout(
        Duration::from_secs(2),
        seq_remote::dial(&phone, host.into(), &hello),
    )
    .await
    .unwrap()
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn removal_retry_survives_restart_and_network_change() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    c.add(&a).await;
    let kb = b.phones.address().unwrap();
    c.phones.set(false).await.unwrap();
    a.phones.remove(&kb).await.unwrap();
    assert_eq!(a.phones.status()["untold"], json!(["C"]));
    a.phones.set(false).await.unwrap();
    let (again, _joined) = phones(a.dir.path(), 1, "A", &book).await;
    assert_eq!(again.status()["untold"], json!(["C"]));
    c.phones.set(true).await.unwrap();
    assert!(keys(&c).await.contains(&kb));
    again.set(true).await.unwrap();
    again.network_changed();
    timeout(SOON, async {
        while again.status()["untold"] != json!([]) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert!(keys(&c).await == [ka]);
}

#[tokio::test(flavor = "multi_thread")]
async fn hundreds_of_receipts_leave_room_for_remove_and_reconnect() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let ka = b.add(&a).await;
    let kb = b.phones.address().unwrap();
    let retired = (0..500)
        .map(|i| (format!("{i:064x}"), json!(format!("{i:064x}"))))
        .collect::<serde_json::Map<_, _>>();
    let hello = Hello {
        v: VERSION,
        role: Role::Computer,
        sync: true,
        ..Default::default()
    };
    let ep = a.phones.endpoint().unwrap();
    let host = b.phones.endpoint().unwrap().id();
    let mut sync = seq_remote::dial(&ep, host.into(), &hello).await.unwrap();
    let bytes = json!({"retired":retired}).to_string();
    assert!(bytes.len() > 64 * 1024);
    write(&mut sync.send, bytes.as_bytes()).await.unwrap();
    assert!(read(&mut sync.recv, 16).await.unwrap().is_none());
    let disk = || {
        serde_json::from_slice::<Value>(&std::fs::read(b.dir.path().join("phone.json")).unwrap())
            .unwrap()
    };
    assert_eq!(disk()["retired"].as_object().unwrap().len(), 256);
    let ep = a.phones.endpoint().unwrap();
    let host = b.phones.endpoint().unwrap().id();
    let hello = Hello {
        v: VERSION,
        role: Role::Computer,
        ..Default::default()
    };
    let link = seq_remote::dial(&ep, host.into(), &hello).await.unwrap();
    assert!(link.welcome.roster.is_none());
    b.phones.remove(&ka).await.unwrap();
    assert!(disk()["retired"][&ka].is_string());
    assert_eq!(disk()["retired"].as_object().unwrap().len(), 256);
    assert!(!keys(&a).await.contains(&kb));
}

async fn until(what: &str, mut ok: impl AsyncFnMut() -> bool) {
    timeout(SOON, async {
        while !ok().await {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"));
}

/// `here` pastes a link from `there`. Give the window, what it shows and the request on the other screen.
async fn joining(here: &Side, there: &Side) -> (Win, Value, Value) {
    let link = link_for(&there.phones).await;
    let mut win = here.open("/").await;
    let shown = win
        .call("computers.add", json!({ "link": link }))
        .await
        .unwrap()["joining"]
        .take();
    until("a request", async || {
        there.phones.status()["pending"][0].is_object()
    })
    .await;
    let request = there.phones.status()["pending"][0].take();
    (win, shown, request)
}

async fn answer(there: &Side, request: &Value, yes: bool) {
    there
        .phones
        .call("phone.answer", &json!({"key":request["key"],"yes":yes}))
        .await
        .unwrap();
}

fn disk(side: &Side) -> Value {
    std::fs::read(side.dir.path().join("phone.json"))
        .map(|bytes| serde_json::from_slice(&bytes).unwrap())
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_after_allow_takes_back_the_grant_and_keeps_access_off() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let (mut win, _, request) = joining(&b, &a).await;
    answer(&a, &request, true).await;
    until("the grant", async || !keys(&a).await.is_empty()).await;
    // The answer is there. Without the press here it changes nothing on this computer.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(keys(&b).await.is_empty());
    assert_eq!(disk(&b)["devices"].as_array().map_or(0, Vec::len), 0);
    assert_eq!(b.phones.status()["on"], false, "not before it is linked");
    win.call("computers.cancel", json!({})).await.unwrap();
    until("both forgot", async || {
        keys(&a).await.is_empty() && b.phones.status()["listening"] == false
    })
    .await;
    assert!(keys(&b).await.is_empty());
    assert_eq!(b.phones.status()["on"], false);
    assert_eq!(b.phones.status()["untold"], json!([]));
    assert_eq!(a.phones.status()["untold"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_on_the_host_after_allow_leaves_nothing_on_either() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let (mut win, shown, request) = joining(&b, &a).await;
    answer(&a, &request, true).await;
    until("the grant", async || !keys(&a).await.is_empty()).await;
    a.phones
        .remove(request["key"].as_str().unwrap())
        .await
        .unwrap();
    until("the request ends", async || {
        let list = win.call("computers.list", json!({})).await.unwrap();
        list["joining"].is_null()
    })
    .await;
    let late = json!({"key":shown["key"],"digits":shown["digits"]});
    assert!(win.call("computers.confirm", late).await.is_err());
    let list = win.call("computers.list", json!({})).await.unwrap();
    assert!(list["error"].as_str().unwrap().contains("ended"), "{list}");
    until("off again", async || {
        b.phones.status()["listening"] == false
    })
    .await;
    assert!(keys(&a).await.is_empty() && keys(&b).await.is_empty());
    assert_eq!(b.phones.status()["on"], false);
    assert_eq!(
        a.phones.status()["untold"],
        json!([]),
        "nothing left to tell"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_the_host_missed_reaches_it_later() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    b.phones.set(true).await.unwrap();
    let (mut win, _, request) = joining(&b, &a).await;
    answer(&a, &request, true).await;
    until("the grant", async || !keys(&a).await.is_empty()).await;
    a.phones.set(false).await.unwrap();
    win.call("computers.cancel", json!({})).await.unwrap();
    until("a note to tell it", async || {
        b.phones.status()["untold"] == json!(["A"])
    })
    .await;
    assert_eq!(keys(&a).await.len(), 1, "control: it missed the cancel");
    a.phones.set(true).await.unwrap();
    until("told", async || {
        b.phones.network_changed();
        keys(&a).await.is_empty() && b.phones.status()["untold"] == json!([])
    })
    .await;
    assert!(keys(&b).await.is_empty());
    assert_eq!(b.phones.status()["on"], true, "it was on before");
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_a_second_link_keeps_the_first() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let ka = b.add(&a).await;
    let (mut win, _, _) = joining(&b, &a).await;
    win.call("computers.cancel", json!({})).await.unwrap();
    until("nothing to tell", async || {
        b.phones.status()["untold"] == json!([]) && a.phones.status()["pending"] == json!([])
    })
    .await;
    assert_eq!(keys(&b).await, [ka]);
    assert_eq!(keys(&a).await, [b.phones.address().unwrap()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn failed_add_preserves_the_access_switch() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let spent = link_for(&a.phones).await;
    a.phones.call("phone.code_close", &json!({})).await.unwrap();
    let own = link_for(&b.phones).await;
    for on in [false, true] {
        for link in [&spent, &own] {
            b.phones.set(on).await.unwrap();
            let mut win = b.open("/").await;
            assert!(win
                .call("computers.add", json!({ "link": link }))
                .await
                .is_err());
            let status = b.phones.status();
            assert_eq!(
                (&status["on"], &status["listening"]),
                (&json!(on), &json!(on))
            );
        }
    }
    // The person there says no.
    b.phones.set(false).await.unwrap();
    let (_win, _, request) = joining(&b, &a).await;
    answer(&a, &request, false).await;
    until("off again", async || {
        b.phones.status()["listening"] == false
    })
    .await;
    assert_eq!(b.phones.status()["on"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_stay_out_while_a_link_is_tried_with_access_off() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let phone = endpoint(3, &book, false).await;
    let link = link_for(&b.phones).await;
    let first = raw(&b.phones, &phone, &link, Role::Phone).await.unwrap();
    first.conn.close(0u32.into(), b"done");
    b.phones.set(false).await.unwrap();
    let (_win, shown, _) = joining(&b, &a).await;
    assert!(shown["digits"].is_string());
    let hello = Hello {
        v: VERSION,
        ..Default::default()
    };
    let host = b.phones.endpoint().unwrap().id();
    let why = seq_remote::dial(&phone, host.into(), &hello).await;
    assert!(why.err().unwrap().contains("off"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_request_blames_nobody() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let (mut win, _, _) = joining(&b, &a).await;
    a.phones.call("phone.code_close", &json!({})).await.unwrap();
    let mut why = Value::Null;
    until("a reason", async || {
        why = win.call("computers.list", json!({})).await.unwrap()["error"].take();
        why.is_string()
    })
    .await;
    assert_eq!(why, "The request on A ended. Make a new link there.");
}

/// News of another device's removal leaves the link on this screen alone. News of this very device ends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_from_elsewhere_ends_only_that_devices_request() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    c.add(&a).await;
    let kc = c.phones.address().unwrap();
    until("the list", async || keys(&b).await.contains(&kc)).await;
    let binding = |key: &str| {
        let devices = disk(&b)["devices"].take();
        let rows = devices.as_array().unwrap();
        rows.iter().find(|d| d["key"] == *key).unwrap()["binding"].clone()
    };
    let gone = json!({"retired":{(kc.clone()):binding(&kc)}});
    let d = side(4, "D", &book).await;
    let (_win, _, request) = joining(&d, &b).await;
    b.phones.merge(&ka, gone).unwrap();
    assert!(!keys(&b).await.contains(&kc), "control: it went");
    answer(&b, &request, false).await;

    let (_win, _, request) = joining(&a, &b).await;
    assert_eq!(request["key"], ka);
    b.phones.withdraw(&ka, binding(&ka).as_str().unwrap());
    assert_eq!(b.phones.status()["pending"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grant_that_cannot_be_saved_says_so_on_both_screens() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let (mut win, _, request) = joining(&b, &a).await;
    std::fs::create_dir(a.dir.path().join("phone.tmp")).unwrap();
    answer(&a, &request, true).await;
    until("a reason there", async || {
        let why = a.phones.status()["error"].take();
        why.as_str()
            .is_some_and(|w| w.starts_with("B was not added"))
    })
    .await;
    until("a reason here", async || {
        win.call("computers.list", json!({})).await.unwrap()["error"].is_string()
    })
    .await;
    assert!(keys(&a).await.is_empty() && keys(&b).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn joining_shares_its_existing_computers_immediately() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    let kc = b.add(&c).await;
    until("they know each other", async || {
        keys(&a).await.contains(&kc) && keys(&c).await.contains(&ka)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_entries_preserve_good_devices_and_removals() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    c.add(&a).await;
    let kc = c.phones.address().unwrap();
    until("the list", async || keys(&b).await.len() == 2).await;
    let mut saved = disk(&b);
    let unknown = json!({"role":"future","key":"future","name":"future","added_ms":0,"seen_ms":0});
    (saved["devices"].as_array_mut().unwrap()).push(unknown.clone());
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("phone.json"), saved.to_string()).unwrap();
    let (again, _) = phones(other.path(), 2, "B", &book).await;
    assert_eq!(again.computers().len(), 2);
    let retired = json!({(kc.clone()):"0".repeat(64)});
    b.phones
        .merge(&ka, json!({"devices":[unknown],"retired":retired}))
        .unwrap();
    assert!(keys(&b).await == [ka]);
}

/// What a paired computer may and may not add with its list.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_list_adds_only_what_it_may() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    let kb = b.phones.address().unwrap();
    let kc = c.add(&a).await.replace(&ka, &c.phones.address().unwrap());
    until("the list", async || keys(&b).await.contains(&kc)).await;
    let devices = disk(&b)["devices"].take();
    let stale = (devices.as_array().unwrap().iter())
        .find(|d| d["key"] == kc)
        .unwrap()
        .clone();
    // B sleeps through the removal and comes back with its old list.
    b.phones.set(false).await.unwrap();
    a.phones.remove(&kc).await.unwrap();
    let offer = |device: &Value| {
        a.phones.merge(&kb, json!({"devices":[device]})).unwrap();
        a.phones.computers().len()
    };
    let new = |seed: u8| {
        let mut device = stale.clone();
        let key = SecretKey::from_bytes(&[seed; 32]).public();
        device["key"] = json!(seq_remote::ticket::hex(key.as_bytes()));
        device["via"] = json!([]);
        device
    };
    assert_eq!(offer(&stale), 1, "removed");
    let mut own = new(20);
    own["key"] = json!(ka);
    assert_eq!(offer(&own), 1, "itself");
    for (seed, via) in [
        (21, vec![ka.clone()]),
        (22, vec![kc.clone()]),
        (23, vec![kb.clone(); 16]),
        (24, vec!["nonsense".into()]),
    ] {
        let mut device = new(seed);
        device["via"] = json!(via);
        assert_eq!(offer(&device), 1, "a path like {via:?}");
    }
    let mut unbound = new(25);
    unbound["binding"] = json!("");
    assert_eq!(offer(&unbound), 1, "no pairing to name");
    assert_eq!(offer(&new(26)), 2, "control");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_receipt_list_still_takes_the_removal_of_a_known_device() {
    let book = MemoryLookup::new();
    let (a, b, c) = tokio::join!(
        side(1, "A", &book),
        side(2, "B", &book),
        side(3, "C", &book)
    );
    let ka = b.add(&a).await;
    c.add(&a).await;
    let kc = c.phones.address().unwrap();
    until("the list", async || keys(&b).await.contains(&kc)).await;
    let made_up = (0..500)
        .map(|i| (format!("{i:064x}"), json!(format!("{i:064x}"))))
        .collect::<serde_json::Map<_, _>>();
    b.phones.merge(&ka, json!({"retired":made_up})).unwrap();
    assert_eq!(disk(&b)["retired"].as_object().unwrap().len(), 256);
    a.phones.remove(&kc).await.unwrap();
    until("gone there too", async || !keys(&b).await.contains(&kc)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_computer_with_no_record_confirms_a_removal() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    b.add(&a).await;
    let kb = b.phones.address().unwrap();
    b.phones.set(false).await.unwrap();
    // Set up again from nothing under the same key.
    let fresh = tempfile::tempdir().unwrap();
    let (again, _joined) = phones(fresh.path(), 2, "B", &book).await;
    again.set(true).await.unwrap();
    a.phones.remove(&kb).await.unwrap();
    assert_eq!(a.phones.status()["untold"], json!([]));
}

/// The words of the device list name the right side and the right cause.
#[tokio::test(flavor = "multi_thread")]
async fn the_device_list_says_why_one_is_away() {
    let book = MemoryLookup::new();
    let (a, b) = tokio::join!(side(1, "A", &book), side(2, "B", &book));
    let phone = endpoint(3, &book, false).await;
    let link = link_for(&b.phones).await;
    let first = raw(&b.phones, &phone, &link, Role::Phone).await.unwrap();
    first.conn.close(0u32.into(), b"done");
    let ka = b.add(&a).await;
    let mut win = b.open("/").await;
    let mut row = async |key: &str| {
        let list = win.call("computers.devices", json!({})).await.unwrap();
        let rows = list["devices"].as_array().unwrap().clone();
        rows.into_iter().find(|d| d["key"] == key).unwrap()
    };
    let pocket = seq_remote::ticket::hex(phone.id().as_bytes());
    let mut seen = Value::Null;
    until("the phone left", async || {
        seen = row(&pocket).await;
        seen["state"] == "Offline"
    })
    .await;
    assert_eq!(seen["reason"], Value::Null, "a closed page is no fault");

    // A forgets this computer without a word: its list was lost.
    a.phones.set(false).await.unwrap();
    let fresh = tempfile::tempdir().unwrap();
    let (again, _joined) = phones(fresh.path(), 1, "A", &book).await;
    again.set(true).await.unwrap();
    let mut far = b.open(&format!("/computer/{ka}")).await;
    far.link("refused").await;
    assert_eq!(row(&ka).await["state"], "Removed this one");
    b.phones.set(false).await.unwrap();
    let off = row(&ka).await;
    assert_eq!(off["reason"], "Device access is off on this computer.");
}

/// A wire between two computers that the test can cut: datagrams go through while it is `open`.
async fn wire(to: Endpoint) -> (EndpointAddr, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let left = Arc::new(AtomicUsize::new(usize::MAX));
    let near = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = EndpointAddr::from_parts(to.id(), [TransportAddr::Ip(near.local_addr().unwrap())]);
    let far = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    far.connect(to.bound_sockets()[0]).await.unwrap();
    let back = left.clone();
    tokio::spawn(async move {
        let (mut up, mut down) = (vec![0; 65536], vec![0; 65536]);
        let mut from = None;
        loop {
            tokio::select! {
                Ok((n, who)) = near.recv_from(&mut up) => {
                    from = Some(who);
                    let _ = far.send(&up[..n]).await;
                }
                Ok(n) = far.recv(&mut down) => {
                    if back.load(Ordering::Relaxed) > 0 {
                        if let Some(who) = from { let _ = near.send_to(&down[..n], who).await; }
                    }
                }
            }
        }
    });
    (addr, left)
}

/// A computer on a thread of its own, with access on. One word on the channel stops everything it runs, as sleep does,
/// until the channel goes.
async fn sleeper(
    seed: u8,
    name: &'static str,
    book: &MemoryLookup,
) -> (Side, std::sync::mpsc::Sender<()>) {
    let (sleep, asleep) = std::sync::mpsc::channel();
    let (made, side_made) = tokio::sync::oneshot::channel();
    let book = book.clone();
    std::thread::spawn(move || {
        let one = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        one.block_on(async {
            let it = side(seed, name, &book).await;
            it.phones.set(true).await.unwrap();
            let _ = made.send(it);
            while let Err(std::sync::mpsc::TryRecvError::Empty) = asleep.try_recv() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let _ = asleep.recv();
        });
    });
    (side_made.await.unwrap(), sleep)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_window_whose_link_died_in_its_sleep_dials_again_soon_after_waking() {
    let book = MemoryLookup::new();
    let here = side(1, "Aster", &book).await;
    let (there, sleep) = sleeper(2, "Birch", &book).await;
    let key = here.add(&there).await;
    let mut win = here.open(&format!("/computer/{key}")).await;
    win.link("online").await;
    // Awake and answering: the link stays.
    here.phones.network_changed();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(win.call("home", json!({})).await.is_ok());
    assert!(win.links.is_empty(), "{:?}", win.links);
    sleep.send(()).unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    here.phones.network_changed();
    timeout(Duration::from_secs(7), win.link("away"))
        .await
        .expect("within seconds of waking");
}

#[tokio::test(flavor = "multi_thread")]
async fn handshakes_that_never_finish_keep_no_known_device_out() {
    let (book, apart) = (MemoryLookup::new(), MemoryLookup::new());
    let a = side(1, "A", &book).await;
    let phone = endpoint(3, &book, false).await;
    let link = link_for(&a.phones).await;
    let first = raw(&a.phones, &phone, &link, Role::Phone).await.unwrap();
    first.conn.close(0u32.into(), b"done");
    let host = a.phones.endpoint().unwrap();
    // Each stranger's first words arrive and the answer never does.
    let mut strangers = vec![];
    for seed in 60..80 {
        let (addr, left) = wire(host.clone()).await;
        left.store(0, std::sync::atomic::Ordering::Relaxed);
        let ep = endpoint(seed, &apart, false).await;
        strangers.push(tokio::spawn(async move {
            let _ = ep.connect(addr, seq_remote::ALPN).await;
        }));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let hello = Hello {
        v: VERSION,
        ..Default::default()
    };
    timeout(
        Duration::from_secs(2),
        seq_remote::dial(&phone, host.id().into(), &hello),
    )
    .await
    .expect("let in at once")
    .unwrap();
    strangers.iter().for_each(|s| s.abort());
}
