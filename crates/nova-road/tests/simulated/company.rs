//! A real host, its streams and the outboxes of a desk. No public addresses.
use super::{
    devices::support::Memory,
    net::Net,
    play::clear,
    window::{Saved, Window},
};
use nova_desk::{Desk, Is, Out, Reach, Side, Strip};
use nova_host::{Limits, Options, Pretend};
use nova_link::connect;
use nova_model::{Answer, AskId, Down, How, Mark, ThingId, Up};
use nova_road::{Device, Identity, RelayMode};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{sleep, timeout},
};

#[path = "delay.rs"]
mod delay;

#[cfg(feature = "relay-test")]
#[path = "gap.rs"]
mod gap;

async fn device(net: &Net, at: u8) -> Device {
    let who = Identity::open(Memory::new()).expect("new device");
    let builder = net.builder(at, who.id());
    who.bind(builder, RelayMode::Disabled).await.expect("private network")
}

struct Host {
    device: Device,
    engine: JoinHandle<Result<(), String>>,
    dir: tempfile::TempDir,
}

impl Host {
    async fn start(net: &Net, port: u8, name: &str) -> Self {
        Self::serve(device(net, port).await, name)
    }

    fn serve(device: Device, name: &str) -> Self {
        let door = Box::new(device.door());
        Self::in_folder(device, name, tempfile::tempdir().expect("host folder"), door)
    }

    fn in_folder(device: Device, name: &str, dir: tempfile::TempDir, door: Box<dyn nova_link::Door>) -> Self {
        let options = Options {
            name: name.into(),
            folder: dir.path().into(),
            limits: Limits::default(),
            agents: vec![Arc::new(Pretend { log: dir.path().join("turns") })],
            tools: None,
            outside: vec![],
            keys: None,
        };
        let engine = tokio::spawn(nova_host::run_with_door(options, Some(door)));
        Self { dir, device, engine }
    }

    async fn pair(&self, device: &Device) -> nova_road::Road {
        let invite = self.device.invite().await.expect("offer");
        device.pair(invite.link(), invite.digits()).await.expect("pair")
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("turns")).expect("pretend log")
    }

    async fn end(self) {
        self.engine.abort();
        let _ = self.engine.await;
        self.device.close().await;
    }
}

fn question(w: &Window, thread: ThingId) -> Option<AskId> {
    (0..w.desk.rows(thread)).find_map(|at| match w.desk.row(thread, at)?.is {
        Is::Ask(ask) if ask.open => Some(ask.id),
        _ => None,
    })
}

async fn work(w: &mut Window, name: &str) -> ThingId {
    w.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
    let thread = w.desk.new_tab(Strip::Agent);
    let first = format!("ready {name}");
    w.say(thread, &format!("choose north, south\nsay {first}\nwait")).expect("say");
    w.until(|w| question(w, thread).is_some()).await.expect("question");
    let ask = question(w, thread).expect("open question");
    w.desk.answer(thread, ask, Answer::Picked(vec![1]));
    w.until(|w| w.view(thread).contains(&(false, first.clone()))).await.expect("answer");
    let steer = format!("more {name}");
    w.desk.typed(thread, &steer);
    w.desk.send(thread, Some(How::Now));
    w.until(|w| w.view(thread).contains(&(false, format!("And: {steer}")))).await.expect("steer");
    w.desk.stop(thread);
    w.until(|w| w.desk.thing(thread).is_some_and(|t| t.mark == Mark::Seen)).await.expect("stop");
    thread
}

#[tokio::test(start_paused = true)]
async fn three_writers_and_a_slow_reader_removed_in_the_middle() {
    let net = Net::new(41, clear());
    let host = Host::start(&net, 0, "shared").await;
    let (one, two, three) = tokio::join!(device(&net, 1), device(&net, 2), device(&net, 3));
    let mut a = Window::new(host.pair(&one).await, Saved::new(), 11);
    let mut b = Window::new(host.pair(&two).await, Saved::new(), 12);
    let mut c = Window::new(host.pair(&three).await, Saved::new(), 13);
    let (shared, _, _) = tokio::join!(work(&mut a, "red"), work(&mut b, "blue"), work(&mut c, "green"));
    let history = host.log();
    for name in ["red", "blue", "green"] {
        assert_eq!(history.lines().filter(|s| *s == format!("steer more {name}")).count(), 1);
        assert_eq!(history.lines().filter(|s| s.starts_with("say choose") && s.contains(name)).count(), 1);
    }
    assert_eq!(history.lines().filter(|s| s.starts_with("answer ")).count(), 3);
    assert_eq!(history.lines().filter(|s| *s == "stop").count(), 3);
    b.open(shared).await.expect("second reader");
    c.open(shared).await.expect("third reader");
    a.say(shared, "type 600").expect("stream");
    c.until(|w| w.pieces.len() >= 5).await.expect("first words");
    let read = c.pieces.len();
    // Leave this reader stopped for more updates than fit in the client queue.
    tokio::try_join!(a.until(|w| w.pieces.len() >= 350), b.until(|w| w.pieces.len() >= 350)).expect("others progress");
    assert!(read < 350 && a.pieces.len() < 600);
    host.device.remove(three.id()).await.expect("remove");
    assert!(host.device.path(three.id()).expect("path").is_none());
    assert_eq!(host.device.devices().expect("grants").len(), 2);
    let reply = (1..=600).fold(String::from("Typing:"), |s, n| s + &format!(" {n}"));
    tokio::try_join!(a.until(|w| w.has(shared, &reply)), b.until(|w| w.has(shared, &reply))).expect("all words");
    assert_eq!(a.view(shared), b.view(shared));
    c.until(|w| !w.here() && w.byes > 0).await.expect("reader closes");
    assert!(!c.has(shared, &reply));
    let before = (c.pieces.len(), c.welcomes);
    c.say(shared, "say after removal").expect("queued here only");
    b.say(shared, "say still here").expect("remaining writer");
    tokio::try_join!(a.until(|w| w.has(shared, "still here")), b.until(|w| w.has(shared, "still here")))
        .expect("remaining readers");
    sleep(Duration::from_secs(5)).await;
    // A broken stream can say Away before the next connection explains the refusal.
    // Only that notice may be waiting. It must already be here, with no new host data.
    if c.desk.computers()[0].words == nova_link::AWAY {
        let byes = c.byes;
        timeout(Duration::ZERO, c.step()).await.expect("the reason for removal").expect("reader");
        assert_eq!(c.byes, byes + 1);
    }
    assert_eq!(c.desk.computers()[0].words, "The other computer did not let you in. Ask for a new code.");
    assert_eq!((c.pieces.len(), c.welcomes), before);
    assert!(!c.here() && !c.has(shared, &reply) && !c.has(shared, "still here"));
    assert!(timeout(Duration::from_secs(1), c.step()).await.is_err());
    assert!(!host.log().contains("after removal"));
    assert_eq!(a.view(shared), b.view(shared));
    drop((a, b, c));
    host.end().await;
}

/// One desk's saved outbox and two different roads. Route by the desk's own name, never by the active tab.
struct Both {
    desk: Desk,
    saved: Saved,
    sends: [mpsc::UnboundedSender<Up>; 2],
    news: [mpsc::Receiver<Down>; 2],
}

const ROADS: [&str; 2] = ["left", "right"];

impl Both {
    fn new(first: nova_road::Road, second: nova_road::Road) -> Self {
        let mut desk = Desk::open(Saved::new(), 1_750_000_000_000, 25_u128.to_le_bytes());
        for road in ROADS {
            desk.link(road);
        }
        desk.focus(false);
        let [(s1, r1), (s2, r2)] = [first, second].map(|road| connect(road, "two hosts"));
        Self { desk, saved: Saved::new(), sends: [s1, s2], news: [r1, r2] }
    }

    fn flush(&mut self) {
        for out in self.desk.take() {
            match out {
                Out::Keep { name, bytes: Some(bytes), .. } => {
                    self.saved.insert(name, bytes);
                }
                Out::Keep { name, bytes: None, .. } => {
                    self.saved.remove(&name);
                }
                Out::Say { road, up } => {
                    let at = ROADS.iter().position(|r| *r == road).expect("known road");
                    self.sends[at].send(up).expect("live link");
                }
                Out::Show(_) => {}
            }
        }
    }

    async fn until(&mut self, ready: impl Fn(&Desk) -> bool) {
        timeout(Duration::from_secs(30), async {
            self.flush();
            while !ready(&self.desk) {
                let [one, two] = &mut self.news;
                let (at, down) = tokio::select! {
                    down=one.recv()=>(0,down),
                    down=two.recv()=>(1,down)
                };
                let down = down.expect("a link");
                assert!(!matches!(&down, Down::Done { outcome: nova_model::Outcome::No(_), .. }));
                self.desk.hear(ROADS[at], down);
                self.flush();
            }
        })
        .await
        .expect("both computers make progress");
    }
}

fn shows(desk: &Desk, thread: ThingId, words: &str) -> bool {
    (0..desk.rows(thread))
        .filter_map(|i| desk.row(thread, i))
        .any(|row| matches!(row.is,Is::Words {text,live:false} if text==words))
}

#[tokio::test(start_paused = true)]
async fn one_window_on_two_hosts_keeps_each_act_on_its_own_road() {
    let net = Net::new(42, clear());
    let (a, b, client) = tokio::join!(Host::start(&net, 0, "left"), Host::start(&net, 1, "right"), device(&net, 2));
    let mut window = Both::new(a.pair(&client).await, b.pair(&client).await);
    window.until(|d| d.computers().len() == 2 && d.computers().iter().all(|c| c.reach == Reach::Here)).await;
    let spaces = [0, 1].map(|i| window.desk.make_project(i, ROADS[i], None));
    window.until(|d| spaces.iter().all(|id| d.projects().iter().any(|p| p.id == *id))).await;
    let threads = [0, 1].map(|i| {
        // Only the panes in front watch their replies.
        let id = if i == 0 {
            window.desk.new_tab(Strip::Agent)
        } else {
            window.desk.split(Side::Right).expect("second pane")
        };
        window.desk.choose_project(id, spaces[i]);
        window.desk.typed(id, &format!("say {}", ROADS[i]));
        window.desk.send(id, Some(How::Next));
        window.flush();
        id
    });
    window.until(|d| shows(d, threads[0], "left") && shows(d, threads[1], "right")).await;
    a.device.remove(client.id()).await.expect("remove on the first host");
    window.until(|d| d.computers()[0].reach == Reach::Away && d.computers()[1].reach == Reach::Here).await;
    window.desk.typed(threads[0], "say waiting");
    window.desk.send(threads[0], Some(How::Next));
    window.desk.typed(threads[1], "say second");
    window.desk.send(threads[1], Some(How::Next));
    window.until(|d| shows(d, threads[1], "second")).await;
    sleep(Duration::from_secs(2)).await;
    let turns =
        |h: &Host| h.log().lines().filter(|line| line.starts_with("say ")).map(String::from).collect::<Vec<_>>();
    assert_eq!(turns(&a), ["say say left"]);
    assert_eq!(turns(&b), ["say say right", "say say second"]);
    drop(window);
    tokio::join!(a.end(), b.end());
}

#[tokio::test(start_paused = true)]
async fn the_relay_sees_sizes_but_the_road_does_not_shrink_repetition() {
    use crate::net::MARK;
    use nova_link::{Door as _, Road as _, Stream};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn send(net: &Net, from: &mut dyn Stream, to: &mut dyn Stream, data: &[u8]) -> usize {
        let start = net.count().relay;
        let mut got = vec![0; data.len()];
        from.write_all(data).await.expect("write");
        timeout(Duration::from_secs(5), to.read_exact(&mut got)).await.expect("one write is enough").expect("read");
        assert_eq!(data, got);
        sleep(Duration::from_millis(400)).await;
        net.count().relay - start
    }

    let net = Net::new(53, clear());
    let (host, client) = tokio::join!(device(&net, 0), device(&net, 1));
    let mut door = host.door();
    let offer = host.invite().await.expect("invitation");
    let road = client.pair(offer.link(), offer.digits()).await.expect("pair");
    let mut a = road.dial().await.expect("window");
    let mut b = door.next().await.expect("host");
    sleep(Duration::from_millis(500)).await;
    // Only public fixtures. Count all QUIC packets, including acknowledgements and retries.
    let repeated = MARK.repeat(512);
    let varied: Vec<u8> = (0..repeated.len() / 4).flat_map(|n| (n as u32).to_be_bytes()).collect();
    assert_eq!(repeated.len(), varied.len());
    for direction in ["up", "down"] {
        let short = send(&net, &mut *a, &mut *b, MARK).await;
        let same = send(&net, &mut *a, &mut *b, &repeated).await;
        let different = send(&net, &mut *a, &mut *b, &varied).await;
        eprintln!(
            "{direction} {} bytes sent {short}, {} repeated sent {same}, {} varied sent {different}",
            MARK.len(),
            repeated.len(),
            varied.len()
        );
        assert!(!net.count().readable);
        assert!(short > 0 && short < same && short < different);
        assert!(same >= repeated.len() && different >= varied.len(), "application bytes shared compression history");
        std::mem::swap(&mut a, &mut b);
    }
}

/// MEASURING ONLY: how long a piece of an answer waits on a slow line behind the names of all files. Slow 3G: 400 kbit/s.
/// cargo test --release -p nova-road --test simulated -- --ignored --exact company::names_on_a_slow_line --nocapture
#[tokio::test(start_paused = true)]
#[ignore]
async fn names_on_a_slow_line() {
    use crate::net::{Day, Router};
    use nova_link::{Door as _, Road as _};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for (before, name) in [(0, "alone"), (64_029, "1,855 files"), (910_073, "20,000 files")] {
        let mut all = vec![];
        for seed in 0..5 {
            let net = Net::new(53 + seed, Day { delay: 200, loss: 0, rate: 400_000, router: [Router::Open; 2], ..clear() });
            let (host, client) = tokio::join!(device(&net, 0), device(&net, 1));
            let mut door = host.door();
            let offer = host.invite().await.expect("invitation");
            let road = client.pair(offer.link(), offer.digits()).await.expect("pair");
            let mut phone = road.dial().await.expect("window");
            let mut computer = door.next().await.expect("host");
            sleep(Duration::from_millis(500)).await;
            let mut got = vec![0; before + 200];
            let start = tokio::time::Instant::now();
            let sends = async {
                computer.write_all(&vec![7; before + 200]).await.expect("write");
                computer.flush().await.expect("flush");
            };
            let (_, read) = tokio::join!(sends, timeout(Duration::from_secs(120), phone.read_exact(&mut got)));
            read.expect("in two minutes").expect("read");
            all.push(start.elapsed().as_millis());
        }
        all.sort_unstable();
        eprintln!("a piece of 200 bytes behind the names, {name}: {} ms ({}..{})", all[2], all[0], all[4]);
    }
}

#[path = "guest.rs"]
mod guest;

/// The engine boots without a line. Its host had saved the grant, but the window lost the receipt.
#[tokio::test(start_paused = true)]
async fn finish_an_approved_pair_after_booting_offline_for_twelve_minutes() {
    use nova_road::Control;

    for remove in [false, true] {
        let net = Net::new(748, clear());
        let host = Host::start(&net, 0, "host").await;
        let store = Memory::new();
        let open = || async {
            let profile = Identity::open(store.clone()).expect("open profile");
            let builder = net.builder(1, profile.id());
            profile.bind(builder, RelayMode::Disabled).await.expect("window")
        };
        let first = open().await;
        {
            let offer = host.device.invite().await.expect("invite");
            let approved = async {
                while host.device.devices().expect("host list").is_empty() {
                    sleep(Duration::from_millis(1)).await;
                }
            };
            tokio::select! {
                _ = first.pair(offer.link(), offer.digits()) => panic!("already finished"),
                result = timeout(Duration::from_secs(3), approved) => result.expect("grant saved"),
            }
        }
        assert!(first.pending().expect("pending") == [host.device.id()]);
        first.close().await;
        net.cut();
        let prior = net.count().dropped;
        let again = open().await;
        let folder = tempfile::tempdir().expect("folder");
        let mut managed = again.managed(folder.path());
        let startup = tokio::spawn(async move { managed.admit().await });
        sleep(Duration::from_secs(720)).await;
        assert!(!startup.is_finished() && net.count().dropped > prior);
        assert!(again.devices().expect("window list").is_empty());
        if remove {
            host.device.remove(again.id()).await.expect("remove");
        }
        net.restore();
        let control = Control::of(folder.path()).expect("window control");
        if remove {
            sleep(Duration::from_secs(240)).await;
            assert!(control.devices().await.expect("no grant").is_empty());
            assert!(host.device.devices().expect("host list").is_empty());
        } else {
            timeout(Duration::from_secs(60), async {
                while again.devices().expect("window list").is_empty() {
                    sleep(Duration::from_millis(100)).await;
                }
            })
            .await
            .expect("the engine must retry on its own when the line returns");
            assert!(again.pending().expect("pending").is_empty());
            let mut window = Window::new(control.road(host.device.id()), Saved::new(), 819);
            window.until(|w| w.here() && w.listed && w.agents).await.expect("fresh list");
        }
        startup.abort();
        again.close().await;
        host.end().await;
    }
}

#[tokio::test(start_paused = true)]
async fn damaged_packets_on_the_way_in_and_out_still_give_each_word_once() {
    let net = Net::new(714, clear());
    let host = Host::start(&net, 0, "host").await;
    let client = device(&net, 1).await;
    let mut window = Window::new(host.pair(&client).await, Saved::new(), 755);
    window.until(|w| w.here() && w.listed && w.agents).await.expect("live");
    let thread = window.desk.new_tab(Strip::Agent);
    let mut view = vec![];
    for (at, n) in [(1, 8), (0, 12)] {
        let before = net.count().damaged;
        net.damage_next(at, 3);
        let script = format!("type {n}");
        let expected = (1..=n).fold(String::from("Typing:"), |s, i| s + &format!(" {i}"));
        window.say(thread, &script).expect("send");
        window.until(|w| w.has(thread, &expected)).await.expect("whole reply");
        view.extend([(true, script), (false, expected)]);
        assert_eq!(window.view(thread), view);
        assert_eq!(net.count().damaged - before, 3);
    }
    let log = host.log();
    let turns: Vec<_> = log.lines().filter(|s| s.starts_with("say ")).collect();
    assert_eq!(turns, ["say type 8", "say type 12"]);
    assert!(net.count().peak <= crate::net::SLOTS);
    drop(window);
    host.end().await;
}

/// Both homes get new addresses part way through sending a turn. The new reader has no history.
#[tokio::test(start_paused = true)]
async fn a_megabyte_of_text_on_a_slow_line_survives_a_move_at_both_ends() {
    let mut day = clear();
    day.rate = 64_000;
    let net = Net::new(723, day);
    let host = Host::start(&net, 0, "host").await;
    let client = device(&net, 1).await;
    let mut writer = Window::new(host.pair(&client).await, Saved::new(), 115);
    writer.until(|w| w.here() && w.listed && w.agents).await.expect("first list");
    let thread = writer.desk.new_tab(Strip::Agent);
    let mut history = vec![];
    for turn in 1..=3 {
        let words = format!("{}end", format!("{turn} 雨 café ").repeat(15_000));
        let script = format!("say {words}");
        let start = net.count().bytes;
        writer.say(thread, &script).expect("send");
        if turn == 2 {
            timeout(Duration::from_secs(30), async {
                while net.count().bytes - start < words.len() / 3 {
                    sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .expect("a partial message in flight");
            assert!(!host.log().contains(&script));
            net.cut();
            net.move_node(0);
            net.move_node(1);
            sleep(Duration::from_secs(32)).await;
            net.restore();
        }
        let sent = tokio::time::Instant::now();
        let result = writer.until(|w| w.has(thread, &words)).await;
        let sizes: Vec<_> = writer.view(thread).iter().map(|(_, text)| text.len()).collect();
        let calls = std::fs::read_to_string(host.dir.path().join("turns")).unwrap_or_default();
        eprintln!(
            "turn {turn}, {:?}, rows {sizes:?}, {} calls, {} welcomes, {} byes, path {:?}, count {:?}",
            sent.elapsed(),
            calls.lines().filter(|s| s.starts_with("say ")).count(),
            writer.welcomes,
            writer.byes,
            client.path(host.device.id()),
            net.count()
        );
        result.expect("exact reply");
        history.extend([(true, script), (false, words)]);
        assert!(writer.view(thread) == history);
    }
    assert_eq!(host.log().lines().filter(|line| line.starts_with("say ")).count(), 3);
    let total: usize = history.iter().map(|(_, s)| s.len()).sum();
    assert!(total > 1 << 20);
    drop(writer);
    let road = client.road(host.device.id()).expect("grant");
    let mut new = Window::new(road, Saved::new(), 116);
    new.until(|w| w.listed && w.here() && w.agents).await.expect("new list");
    let start = tokio::time::Instant::now();
    // Loaded means the first part is visible. The last item may still be on the wire.
    timeout(Duration::from_secs(180), async {
        new.open(thread).await.expect("new history");
        let (_, last) = history.last().expect("last reply");
        new.until(|w| w.has(thread, last)).await.expect("last part of the history");
    })
    .await
    .expect("all parts within the original deadline");
    let rows = new.view(thread);
    eprintln!(
        "{} rows, {total} bytes expected over 64000 bit/s in {:?}, peak {} packets",
        rows.len(),
        start.elapsed(),
        net.count().peak
    );
    assert!(rows == history, "the new reader lost or repeated some text");
    assert!(net.count().dropped > 0 && net.count().peak <= crate::net::SLOTS);
    drop(new);
    host.end().await;
}
