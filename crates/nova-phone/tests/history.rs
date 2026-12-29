//! Open a cold chat on a paired phone, with the host and private relay already warm.
//! cargo test --release --locked -p nova-phone --test history -- --nocapture
#![allow(clippy::unwrap_used)]
#[path = "../../nova-road/tests/support/mod.rs"]
mod support;

use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use nova_host::{Limits, Options, Pretend, Within};
use nova_model::{Body, ItemId, Kind, Mark, Pick, Said, Sent, Thing, ThingId, Who, Workspace, WorkspaceId};
use nova_phone::Phone;
use nova_road::{Device, Identity};
use nova_store::{Keep, Store};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    net::Ipv4Addr,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::mpsc, time::timeout};

const SIZES: [usize; 2] = [2_000, 20_000];
const NEWEST: usize = 100;
const OLDER: usize = 100;

// Equal-width numbers keep the two pages the same size.
fn message(n: usize) -> String {
    if n % 2 == 1 {
        format!("Check the ferry at berth {n:05}.")
    } else {
        format!("Entry {n:05}. The crew inspected the ramp and replaced one marker.")
    }
}

fn seed(folder: &Path) -> [ThingId; 2] {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let space = WorkspaceId::new();
    store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(space, "Port".into(), None, w.now))).unwrap();
    SIZES.map(|size| {
        let id = ThingId::new();
        let pick = Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None };
        store
            .write(Keep::Soon, |w| {
                let kind = Kind::Thread { pick: Some(pick) };
                w.put_thing(Thing {
                    mark: Mark::Seen,
                    settled: true,
                    line: message(size),
                    ..Thing::new(id, space, kind, format!("Log {size:05}"), w.now)
                })
            })
            .unwrap();
        // Each write holds its changed items for listeners. Keep the batches small.
        for start in (0..size).step_by(500) {
            let end = (start + 500).min(size);
            store
                .write(Keep::Soon, |w| {
                    for n in start + 1..=end {
                        let text = message(n);
                        let body = if n % 2 == 1 {
                            Body::Said(Said {
                                by: Who::Me,
                                text,
                                files: vec![],
                                pick: None,
                                sent: Sent::Taken,
                                answers: vec![],
                                left_out: false,
                            })
                        } else {
                            Body::Words { text, done: true }
                        };
                        w.add(id, ItemId::new(), None, body)?;
                    }
                    assert_eq!(w.last(id)?, end as u64);
                    Ok(())
                })
                .unwrap();
        }
        id
    })
}

async fn host(folder: &Path, relay: &str) -> (Device, Within) {
    let mode = RelayMode::Custom(relay.parse::<RelayUrl>().unwrap().into());
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let device = Identity::open(support::Memory::new()).unwrap().bind(builder, mode).await.unwrap();
    timeout(Duration::from_secs(10), device.wait_online()).await.unwrap();
    let options = Options {
        folder: folder.into(),
        name: "Studio".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: folder.join("turns") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    let engine = Within::new(options, Some(Box::new(device.door())));
    (device, engine)
}

struct Screen {
    app: Phone,
    frames: mpsc::UnboundedReceiver<(Instant, Value)>,
    view: Value,
    rows: Vec<Value>,
    serial: u64,
}

impl Screen {
    fn open(folder: &Path, url: &str, keys: Arc<support::Memory>) -> Self {
        let (send, frames) = mpsc::unbounded_channel();
        let app = Phone::open(folder.into(), Some(url.into()), keys, move |text| {
            let arrived = Instant::now();
            send.send((arrived, serde_json::from_str(text).unwrap())).unwrap();
        })
        .unwrap();
        Self { app, frames, view: json!({}), rows: vec![], serial: 0 }
    }

    fn press(&mut self, action: Value) -> Instant {
        self.serial += 1;
        let command = action.to_string();
        let start = Instant::now();
        assert!(self.app.press(self.serial, command));
        start
    }

    async fn until(&mut self, label: &str, ready: impl Fn(&Self) -> bool) -> Instant {
        timeout(Duration::from_secs(30), async {
            loop {
                let (arrived, frame) = self.frames.recv().await.expect("phone still open");
                assert!(frame["note"].is_null(), "phone reported an error during {label}");
                for (key, change) in frame["view"].as_object().unwrap() {
                    if key == "rows" {
                        assert_eq!(change["from"], 0, "expected a prepend during {label}");
                        assert_eq!(change["gone"], 0, "existing rows were replaced during {label}");
                        self.rows.splice(..0, change["fresh"].as_array().unwrap().iter().cloned());
                    } else {
                        self.view[key] = change.clone();
                    }
                }
                self.app.drawn();
                if frame["ack"] == self.serial && ready(self) {
                    return arrived;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("waiting for {label}, got {} rows", self.rows.len()))
    }

    fn check(&self, size: usize, count: usize) {
        assert_eq!(self.rows.len(), count);
        assert_eq!(self.view["older"], true);
        assert_eq!(self.view["running"], false);
        assert_eq!(self.view["saved"], false);
        assert_eq!(self.view["reach"], "Here");
        let mut ids = HashSet::new();
        for (n, row) in (size - count + 1..=size).zip(&self.rows) {
            assert!(ids.insert(row["id"].as_str().unwrap()), "duplicate row {n}");
            assert_eq!(row["text"], message(n));
            if n % 2 == 1 {
                assert_eq!(row["by"], "you");
            } else {
                assert_eq!(row["live"], false);
            }
        }
    }
}

async fn open_chat(
    device: &Device,
    url: &str,
    keys: &Arc<support::Memory>,
    id: ThingId,
    size: usize,
) -> (Duration, usize) {
    // Only the grant survives. A new root and Desk exclude both the saved page and in-memory chats.
    let phone = tempfile::tempdir().unwrap();
    let mut screen = Screen::open(phone.path(), url, keys.clone());
    if device.devices().unwrap().is_empty() {
        let code = device.invite().await.unwrap();
        screen.press(json!({"action":"pair","link":code.link(),"digits":code.digits()}));
    }
    let thread = json!(id);
    screen
        .until("list", |s| {
            s.view["reach"] == "Here"
                && s.view["threads"]
                    .as_array()
                    .is_some_and(|threads| threads.iter().any(|t| t["id"] == thread && t["settled"] == true))
        })
        .await;
    assert!(screen.rows.is_empty() && screen.view["current"] != thread);
    let start = screen.press(json!({"action":"open","thread":thread}));
    let end = screen.until("newest page", |s| s.view["current"] == thread && !s.rows.is_empty()).await;
    screen.check(size, NEWEST);
    let newest = screen.rows.clone();
    let bytes = serde_json::to_vec(&newest).unwrap().len();
    screen.press(json!({"action":"older","thread":thread}));
    screen.until("older page", |s| s.rows.len() > NEWEST).await;
    screen.check(size, NEWEST + OLDER);
    assert_eq!(screen.view["current"], thread);
    assert!(screen.rows.ends_with(&newest), "prepending changed the rows already on screen");
    let peers = device.devices().unwrap();
    assert_eq!(peers.len(), 1);
    assert!(device.path(peers[0].id).unwrap().unwrap().relay);
    (end - start, bytes)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cold_chat_opens_at_the_end_and_prepends_older_messages() {
    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.unwrap();
    let url = format!("http://{}", relay.http_addr().unwrap());
    let folder = tempfile::tempdir().unwrap();
    let ids = seed(folder.path());
    let (device, _host) = host(folder.path(), &url).await;
    let keys = support::Memory::new();

    // Pair once and warm both histories. Alternate which one goes first in each measured round.
    let samples = if cfg!(debug_assertions) { 2 } else { 30 };
    let mut times = [vec![], vec![]];
    let mut row_bytes = None;
    for round in 0..=samples {
        for index in [round % 2, 1 - round % 2] {
            let (elapsed, bytes) = open_chat(&device, &url, &keys, ids[index], SIZES[index]).await;
            assert_eq!(bytes, *row_bytes.get_or_insert(bytes));
            if round != 0 {
                times[index].push(elapsed);
            }
        }
    }
    // The callback supplies the native projection. JSON row bytes exclude the envelope and are not process RSS.
    println!(
        "Open to Rust phone callback, {samples} cold profiles per size, {NEWEST} rows, {} JSON bytes",
        row_bytes.unwrap()
    );
    let mut median = [0.; 2];
    for (i, times) in times.iter_mut().enumerate() {
        times.sort_unstable();
        let ms = |p: usize| times[(samples * p).div_ceil(100) - 1].as_secs_f64() * 1000.;
        median[i] = ms(50);
        println!("{} messages, p50 {:.3} ms, p95 {:.3} ms", SIZES[i], median[i], ms(95));
    }
    let ratio = median[1] / median[0];
    println!("20k / 2k p50 ratio {ratio:.3}, target <= 1.10");
    if !cfg!(debug_assertions) {
        assert!(ratio <= 1.10, "opening 20k was more than 10% slower");
    }
}
