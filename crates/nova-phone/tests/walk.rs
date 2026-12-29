//! The view a phone gets, through an encrypted road to a real host with its own pretend agent.
#![allow(clippy::unwrap_used)]
#[path = "../../nova-road/tests/support/mod.rs"]
mod support;

use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use nova_host::{Limits, Options, Pretend, Within};
use nova_phone::Phone;
use nova_road::{Device, Identity};
use serde_json::{Value, json};
use std::{net::Ipv4Addr, path::Path, sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::timeout};

struct Screen {
    app: Phone,
    next: mpsc::UnboundedReceiver<Value>,
    serial: u64,
    ack: u64,
    view: Value,
}

impl Screen {
    fn open(folder: &Path, relay: &str, keys: Arc<support::Memory>) -> Self {
        let (write, next) = mpsc::unbounded_channel();
        let app = Phone::open(folder.into(), Some(relay.into()), keys, move |text| {
            write.send(serde_json::from_str(text).unwrap()).unwrap();
        })
        .unwrap();
        Self { app, next, serial: 0, ack: 0, view: json!({"rows":[]}) }
    }

    fn press(&mut self, what: Value) {
        self.serial += 1;
        assert!(self.app.press(self.serial, what.to_string()));
    }

    async fn until(&mut self, label: &str, ready: impl Fn(&Value) -> bool) {
        timeout(Duration::from_secs(40), async {
            while self.ack < self.serial || !ready(&self.view) {
                let event = self.next.recv().await.expect("phone still running");
                self.ack = event["ack"].as_u64().unwrap();
                for (key, change) in event["view"].as_object().unwrap() {
                    if key == "rows" {
                        let start = change["from"].as_u64().unwrap() as usize;
                        let gone = change["gone"].as_u64().unwrap() as usize;
                        let rows = self.view["rows"].as_array_mut().unwrap();
                        rows.splice(start..start + gone, change["fresh"].as_array().unwrap().clone());
                    } else {
                        self.view[key] = change.clone();
                    }
                }
                self.app.drawn();
            }
        })
        .await
        .unwrap_or_else(|_| panic!("waiting for {label}, ack {} of {}", self.ack, self.serial));
    }
}

async fn host(path: &Path, relay: &str, name: &str, keys: Arc<support::Memory>) -> (Device, Within) {
    let mode = RelayMode::Custom(relay.parse::<RelayUrl>().unwrap().into());
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let device = Identity::open(keys).unwrap().bind(builder, mode).await.unwrap();
    timeout(Duration::from_secs(10), device.wait_online()).await.unwrap();
    let options = Options {
        folder: path.into(),
        name: name.into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: path.join("turns") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let host = Within::new(options, Some(Box::new(device.door())));
    (device, host)
}

#[tokio::test]
async fn a_message_crosses_the_road_and_returns_once() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let keys = support::Memory::new();
    let mut screen = Screen::open(phone.path(), &url, keys.clone());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    assert_eq!(screen.view["places"]["deviceSign"], "studio");
    let id = screen.view["current"].clone();
    screen.press(json!({"action":"edit","thread":id,"text":"say Low tide."}));
    screen.press(json!({"action":"send","thread":id,"text":"say Low tide."}));
    screen.until("first answer", |v| v["rows"].as_array().unwrap().iter().any(|row| row["text"] == "Low tide.")).await;
    screen.press(json!({"action":"new"}));
    screen.until("second talk", |v| v["current"].is_string() && v["current"] != id).await;
    let id = screen.view["current"].clone();
    let text = "say The harbour is clear.";
    screen.press(json!({"action":"edit", "thread":id, "text":text}));
    screen.press(json!({"action":"send", "thread":id, "text":text}));
    let replied = |v: &Value| v["rows"].as_array().unwrap().iter().any(|row| row["text"] == "The harbour is clear.");
    screen.until("pretend answer", replied).await;
    assert_eq!(screen.view["threads"][0]["computer"], "Studio");
    assert_eq!(screen.view["computers"][0]["deviceSign"], "studio");
    assert_eq!(screen.view["threads"][0]["deviceSign"], "studio");
    assert_eq!(screen.view["computers"][0]["laptop"], true);
    assert_eq!(screen.view["threads"][0]["laptop"], true);
    assert_eq!(screen.view["threads"][0]["agent"], "pretend");
    let ids = |v: &Value| v["threads"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect::<Vec<_>>();
    let order = ids(&screen.view);
    assert!(order.len() >= 2);
    assert!(order.contains(&id));
    drop(screen);
    keys.locked.store(true, std::sync::atomic::Ordering::Release);
    let mut locked = Screen::open(phone.path(), &url, keys.clone());
    let denied = timeout(Duration::from_secs(5), locked.next.recv()).await.unwrap().unwrap();
    assert_eq!(denied["paired"], false);
    assert!(denied["view"]["threads"].is_null());
    drop(locked);
    keys.locked.store(false, std::sync::atomic::Ordering::Release);
    let mut again = Screen::open(phone.path(), &url, keys);
    let preview = timeout(Duration::from_secs(5), again.next.recv()).await.unwrap().unwrap();
    assert_eq!(preview["preview"], true);
    assert_eq!(preview["view"]["threads"][0]["computer"], "Studio");
    assert_eq!(preview["view"]["threads"][0]["deviceSign"], "studio");
    assert_eq!(preview["view"]["threads"][0]["laptop"], true);
    assert_eq!(preview["view"]["threads"][0]["agent"], "pretend");
    assert_eq!(ids(&preview["view"]), order);
    assert!(preview["view"]["draft"].is_null());
    assert!(preview["view"]["rows"].is_null());
    assert!(!again.app.press(1, json!({"action":"new"}).to_string()));
    // Gate reports its initial focus even though no user action is accepted yet.
    again.press(json!({"action":"active","reading":false}));
    again.app.drawn();
    let connecting = timeout(Duration::from_secs(5), again.next.recv()).await.unwrap().unwrap();
    assert_eq!(ids(&connecting["view"]), order);
    assert_eq!(connecting["view"]["threads"][0]["reach"], "Connecting");
    again.view = connecting["view"].clone();
    again.view["rows"] = connecting["view"]["rows"]["fresh"].clone();
    again.app.drawn();
    again.until("resume without a code", |v| v["reach"] == "Here" && replied(v)).await;
    assert_eq!(ids(&again.view), order);
    assert!(again.view["threads"].as_array().unwrap().iter().all(|r| r["reach"] == "Here"));
    assert_eq!(again.view["rows"].as_array().unwrap().iter().filter(|r| r["text"] == text).count(), 1);
}

#[tokio::test]
async fn picker_changes_apply_only_to_the_displayed_session() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    std::fs::write(computer.path().join("pretend-models"), "Quick\nDeep").unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let keys = support::Memory::new();
    let mut screen = Screen::open(phone.path(), &url, keys.clone());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    let id = screen.view["current"].clone();

    screen.press(json!({"action":"models","thread":id}));
    // The sheet can open before the host has finished listing its agents.
    // Its first frame already contains an empty efforts array.
    screen
        .until("both models and their effort choices", |v| {
            let picker = &v["choosing"];
            picker["efforts"] == json!(["Low", "High"])
                && picker["rows"].as_array().is_some_and(|rows| {
                    ["Quick", "Deep"].iter().all(|name| rows.iter().any(|r| r["name"] == *name && r["n"].is_number()))
                })
        })
        .await;
    let original = screen.view["model"].clone();
    let alternative = screen.view["choosing"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["n"].is_number() && r["on"] == false)
        .unwrap()
        .clone();
    let choose =
        |thread: &Value| json!({"action":"model","thread":thread,"name":alternative["name"],"n":alternative["n"]});
    screen.press(choose(&screen.view["nova"]));
    screen.until("declined stale picker", |_| true).await;
    assert_eq!(screen.view["model"], original);
    screen.press(choose(&id));
    screen.until("model selected", |_| true).await;
    assert_eq!(screen.view["model"][0], alternative["name"]);
    screen.press(json!({"action":"effort","thread":id,"step":0}));
    screen.until("low effort", |_| true).await;
    assert_eq!(screen.view["model"][1], "Low");
    screen.press(json!({"action":"effort","thread":id,"step":1}));
    screen.until("high effort", |_| true).await;
    assert_eq!(screen.view["model"][1], "High");
}

#[tokio::test]
async fn activity_leaves_the_computer_to_its_own_label() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let keys = support::Memory::new();
    let mut screen = Screen::open(phone.path(), &url, keys.clone());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    let second = tempfile::tempdir().unwrap();
    let (laptop, _other) = host(second.path(), &url, "Laptop", support::Memory::new()).await;
    let code = laptop.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen
        .until("both computers", |v| {
            v["computers"].as_array().is_some_and(|rows| rows.len() == 2 && rows.iter().all(|it| it["reach"] == "Here"))
        })
        .await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    let id = screen.view["current"].clone();

    let target = screen.view["computers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] != screen.view["places"]["computer"])
        .unwrap()
        .clone();
    let sign = if target["name"] == "Studio" { "studio" } else { "macbook" };
    assert_eq!(target["deviceSign"], sign);
    screen.press(json!({"action":"computer", "thread":id, "n":target["n"], "name":target["name"]}));
    screen.until("selected destination", |v| v["places"]["computer"] == target["name"]).await;
    assert_eq!(screen.view["places"]["deviceSign"], sign);

    let text = "run cargo test --test routes ## Compare footpaths\nwait";
    screen.press(json!({"action":"edit","thread":id,"text":text}));
    screen.press(json!({"action":"send","thread":id,"text":text}));
    screen
        .until("running step", |v| {
            v["threads"][0]["line"].as_str().is_some_and(|it| it.starts_with("Compare footpaths"))
        })
        .await;
    let row = &screen.view["threads"][0];
    assert!(matches!(row["computer"].as_str(), Some("Studio" | "Laptop")));
    assert_eq!(row["deviceSign"], sign);
    assert_eq!(row["line"], "Compare footpaths");
}

#[tokio::test]
async fn home_receipt_waits_for_the_computer() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let keys = support::Memory::new();
    let mut screen = Screen::open(phone.path(), &url, keys.clone());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    let id = screen.view["current"].clone();

    let text = "ask cargo test";
    screen.press(json!({"action":"edit","thread":id,"text":text}));
    screen.press(json!({"action":"send","thread":id,"text":text}));
    screen.until("permission", |v| v["needs"][0]["row"]["ask"].is_string()).await;
    let ask = screen.view["needs"][0]["row"]["ask"].clone();
    // The desk opens the first waiting card automatically. Check both renderings
    // by turning that exact card before looking for its compact notice.
    screen.until("open Inbox permission", |v| v["inbox"]["rows"][0]["card"]["shows"]["command"] == "cargo test").await;
    let row = &screen.view["inbox"]["rows"][0];
    assert_eq!(row["questionThread"], id);
    let expanded = row["card"]["buttons"].as_array().unwrap();
    assert!(expanded.iter().any(|it| it["words"] == "Allow" && it["main"] == true));
    assert!(expanded.iter().any(|it| it["words"] == "Do not allow" && it["alternative"] == true));
    screen.press(json!({"action":"turn","at":row["at"]}));
    screen.until("compact Inbox permission", |v| v["inbox"]["rows"][0]["card"].is_null()).await;
    let approval = screen.view["inbox"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["notice"]["what"] == "May I run this?")
        .expect("Inbox permission");
    assert_eq!(approval["questionThread"], id);
    let answers = approval["notice"]["answers"].as_array().unwrap();
    assert!(answers.iter().any(|it| it["words"] == "Allow" && it["main"] == true));
    assert!(answers.iter().any(|it| it["words"] == "Do not allow" && it["alternative"] == true));
    screen.press(json!({"action":"active","reading":false}));
    screen.until("background", |_| true).await;
    screen.press(json!({"action":"answer_home","thread":id,"ask":ask,"picks":[1]}));
    screen.until("queued", |_| true).await;
    assert!(screen.view["permissionReceipt"].is_null());
    screen.until("engine heard", |v| v["rows"].as_array().unwrap().iter().any(|r| r["text"] == "Heard Deny")).await;
    assert_eq!(screen.view["permissionReceipt"], json!({"thread":id,"ask":ask,"index":1}));
}

#[tokio::test]
async fn a_rejected_frame_is_replaced_even_without_drawn() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let phone = tempfile::tempdir().unwrap();
    let mut screen = Screen::open(phone.path(), &url, support::Memory::new());
    let initial = timeout(Duration::from_secs(10), screen.next.recv()).await.unwrap().unwrap();
    assert_eq!(initial["full"], true);
    // A decoding error loses this entire frame. Never acknowledge it as drawn.
    screen.press(json!({"action":"resync"}));
    let reset = timeout(Duration::from_secs(10), screen.next.recv()).await.unwrap().unwrap();
    assert_eq!(reset["full"], true);
    assert_eq!(reset["ack"], 1);
    assert_eq!(reset["view"]["rows"]["from"], 0);
    assert_eq!(reset["view"]["rows"]["gone"], 0);
    assert_eq!(reset["view"]["saved"], false);
    screen.app.drawn();
}

#[tokio::test]
async fn photo_reaches_the_computer_before_it_can_be_removed() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let mut screen = Screen::open(phone.path(), &url, support::Memory::new());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair","link":code.link(),"digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    let id = screen.view["current"].clone();
    screen.press(json!({"action":"photo","thread":id,"data":"not a photo"}));
    screen.until("bad input rejected", |_| true).await;
    assert_eq!(screen.view["attachments"], json!([]));
    assert_eq!(screen.view["uploading"], json!([]));
    // A one-pixel black JPEG, with no metadata from a device.
    let data = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAMCAgICAgMCAgIDAwMDBAYEBAQEBAgGBgUGCQgKCgkICQkKDA8MCgsOCwkJDRENDg8QEBEQCgwSExIQEw8QEBD/wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AKp//2Q==";
    screen.press(json!({"action":"photo","thread":id,"data":data}));
    screen.until("uploaded", |v| v["attachments"][0].is_string() && v["uploading"] == json!([])).await;
    let name = screen.view["attachments"][0].clone();
    screen.press(json!({"action":"detach","thread":id,"n":0,"name":"wrong.jpg"}));
    screen.until("wrong attachment refused", |_| true).await;
    assert_eq!(screen.view["attachments"][0], name);
    screen.press(json!({"action":"detach","thread":id,"n":0,"name":name}));
    screen.until("removed", |v| v["attachments"] == json!([])).await;

    // Verify what actually arrived and have the agent read it over a real road.
    let folder = std::fs::read_dir(computer.path().join("pasted")).unwrap().next().unwrap().unwrap().path();
    let path = folder.join(name.as_str().unwrap());
    use base64::prelude::{BASE64_STANDARD, Engine};
    assert_eq!(BASE64_STANDARD.encode(std::fs::read(&path).unwrap()), data);
    let text = format!("read {}\nhold", path.display());
    screen.press(json!({"action":"edit","thread":id,"text":text}));
    screen.press(json!({"action":"send","thread":id,"text":text}));
    let picture = |v: &Value| v["rows"].as_array().unwrap().iter().find(|r| r["made"][0]["kind"] == "Picture").cloned();
    screen.until("agent read the picture", |v| picture(v).is_some()).await;
    let row = picture(&screen.view).unwrap();
    let file = &row["made"][0]["file"];
    for (request, action) in [(1, "small"), (2, "look")] {
        screen.press(json!({"action":action,"thread":id,"row":row["id"],"file":file,"request":request}));
        let copy = timeout(Duration::from_secs(12), async {
            loop {
                let frame = screen.next.recv().await.unwrap();
                screen.app.drawn();
                if frame["copy"]["request"] == request {
                    break frame["copy"].clone();
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(copy["thread"], id);
        assert_eq!(copy["file"], *file);
        assert_eq!(copy["row"], row["id"]);
        assert!(copy["picture"].as_str().is_some_and(|value| !value.is_empty()), "missing {action}");
        if action == "look" {
            assert_eq!(copy["picture"], data);
        }
    }
    std::fs::write(computer.path().join("go"), b"").unwrap();
}

#[tokio::test]
async fn a_stream_finishes_during_a_relay_outage_and_returns_once() {
    let listen = |address| {
        let mut config = ServerConfig::default();
        config.relay = Some(RelayConfig::new(address));
        Server::spawn(config)
    };
    let relay = listen((Ipv4Addr::LOCALHOST, 0).into()).await.unwrap();
    let address = relay.http_addr().unwrap();
    let url = format!("http://{address}");
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    let prompt = "Read the tide log";
    let words: Vec<_> = (1..=10_000).map(|n| format!("tide{n}")).collect();
    let expected = words.join(" ");
    let half = words[..5000].join(" ");
    let mut script = String::new();
    for (i, page) in words.chunks(50).enumerate() {
        if i == 100 {
            script.push_str("hold\n");
        }
        script.push_str(if i == 0 { "say " } else { "more \\s" });
        script.push_str(&page.join(" "));
        script.push('\n');
    }
    std::fs::write(computer.path().join("plays.json"), json!({(prompt):script}).to_string()).unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let mut screen = Screen::open(phone.path(), &url, support::Memory::new());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    let id = screen.view["current"].clone();
    screen.press(json!({"action":"edit","thread":id,"text":prompt}));
    screen.press(json!({"action":"send","thread":id,"text":prompt}));
    let partial = |row: &Value| row["live"] == true && row["text"] == half;
    screen.until("first 5,000 words", |v| v["rows"].as_array().unwrap().iter().any(partial)).await;
    let answer = screen.view["rows"].as_array().unwrap().iter().find(|r| partial(r)).unwrap()["id"].clone();

    // Both endpoints have IP transports disabled. Remove their only route.
    relay.shutdown().await.unwrap();
    screen.until("disconnected", |v| v["reach"] == "Away").await;
    assert!(screen.view["rows"].as_array().unwrap().iter().any(partial));
    std::fs::write(computer.path().join("go"), []).unwrap();

    // Witness the *finished* answer through the computer's local socket before
    // restoring the relay. The phone cannot have received the remaining words.
    let thread = serde_json::from_value(id.clone()).unwrap();
    let (up, mut down) = nova_link::connect(nova_link::Local::of(computer.path()).unwrap(), "observer");
    let mut observer = nova_desk::Desk::open(vec![], 0, [1; 16]);
    observer.link("local");
    timeout(Duration::from_secs(20), async {
        while observer.last_words(thread, 0) != Some(expected.as_str()) {
            for event in observer.take() {
                if let nova_desk::Out::Say { up: message, .. } = event {
                    up.send(message).unwrap();
                }
            }
            observer.hear("local", down.recv().await.unwrap());
            if observer.thing(thread).is_some() && observer.front().thing() != Some(thread) {
                observer.go(nova_desk::View::Thing(thread));
            }
        }
    })
    .await
    .expect("host completed the turn while disconnected");

    let _restored = listen(address).await.unwrap();
    let shown = std::cell::Cell::new(half.len());
    screen
        .until("complete answer", |v| {
            assert_eq!(v["current"], id);
            let rows = v["rows"].as_array().unwrap();
            assert_eq!(rows.iter().filter(|r| r["text"] == prompt).count(), 1);
            let mut answers = rows.iter().filter(|r| r["live"].is_boolean());
            let row = answers.next().expect("partial reply must stay visible during replay");
            assert!(answers.next().is_none(), "duplicate answer");
            assert_eq!(row["id"], answer);
            let text = row["text"].as_str().unwrap();
            assert!(expected.starts_with(text), "words were lost, repeated or reordered");
            assert!(text.len() >= shown.replace(text.len()), "the replay went backwards");
            v["reach"] == "Here" && v["running"] == false && row["live"] == false && text == expected
        })
        .await;
    let turns = std::fs::read_to_string(computer.path().join("turns")).unwrap();
    assert_eq!(turns.lines().filter(|l| l.starts_with("say ")).count(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_burst_of_two_thousand_messages_reaches_the_phone_in_order() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let computer = tempfile::tempdir().unwrap();
    let phone = tempfile::tempdir().unwrap();
    let prompt = "Read the archive";
    let script: String = (1..2000).map(|n| format!("say Entry {n}.\n")).collect();
    std::fs::write(computer.path().join("plays.json"), json!({(prompt):script}).to_string()).unwrap();
    let (desk, _host) = host(computer.path(), &url, "Studio", support::Memory::new()).await;
    let mut screen = Screen::open(phone.path(), &url, support::Memory::new());
    let code = desk.invite().await.unwrap();
    screen.press(json!({"action":"pair", "link":code.link(), "digits":code.digits()}));
    screen.until("initial list", |v| v["reach"] == "Here" && v["nova"].is_string()).await;
    screen.press(json!({"action":"new"}));
    screen.until("new talk", |v| v["current"].is_string()).await;
    let id = screen.view["current"].clone();
    let start = std::time::Instant::now();
    screen.press(json!({"action":"edit","thread":id,"text":prompt}));
    screen.press(json!({"action":"send","thread":id,"text":prompt}));
    screen.until("end of archive", |v| {
        v["running"] == false && v["rows"].as_array().unwrap().iter().any(|r| r["text"] == "Entry 1999.")
    }).await;
    let mut messages = screen.view["rows"].as_array().unwrap().iter().filter(|row| row["text"].is_string());
    assert_eq!(messages.next().unwrap()["text"], prompt);
    let mut ids = std::collections::HashSet::new();
    for n in 1..2000 {
        let row = messages.next().unwrap();
        assert_eq!(row["text"], format!("Entry {n}."));
        assert_eq!(row["live"], false);
        assert!(ids.insert(&row["id"]));
    }
    assert!(messages.next().is_none());
    println!("2,000 messages in the phone projection in {:?}", start.elapsed());
}
