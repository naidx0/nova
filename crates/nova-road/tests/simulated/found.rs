//! Two computers of one person, one of them away for a while: how long until each has the other one back.
use super::*;
use crate::net::{Day, Router};
use iroh::{Endpoint, EndpointAddr, address_lookup::memory::MemoryLookup, endpoint::presets};
use tokio::time::Instant;

/// What became of the one that was away.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// It slept, and all of it goes on.
    Sleeps,
    /// Its battery was empty.
    Dies,
    /// Somebody ended Nova there: the windows hear so, and then the program is gone.
    Stops,
    /// The same, and each line was closed as well.
    Closes,
}

/// Which one was away, and how.
#[derive(Clone, Copy, Debug)]
struct Away {
    /// The first one, on which somebody at the second one works. Otherwise the second one.
    first: bool,
    how: End,
    /// It comes back at another address.
    moved: bool,
    /// Somebody at the first one works on the second one, too.
    both: bool,
    /// No way but the one through a relay.
    relay: bool,
    secs: u64,
}

/// What lies between them: a network with a made-up clock, or this computer's own.
enum Line {
    Made(Net),
    Real(MemoryLookup),
}

impl Line {
    async fn bind(&self, at: u8, keys: Arc<Memory>) -> Device {
        let who = Identity::open(keys).expect("device");
        match self {
            Self::Made(net) => {
                let builder = net.builder(at, who.id());
                who.bind(builder, RelayMode::Disabled).await.expect("private line")
            }
            Self::Real(book) => {
                let builder = Endpoint::builder(presets::Minimal)
                    .clear_ip_transports()
                    .bind_addr("127.0.0.1:0")
                    .expect("an address")
                    .address_lookup(book.clone());
                let it = who.bind(builder, RelayMode::Disabled).await.expect("a line");
                book.set_endpoint_info(EndpointAddr::new(it.id()).with_ip_addr(it.sockets()[0]));
                it
            }
        }
    }
}

/// One computer. On a real line it has a thread of its own, so that it can end with no word to anybody.
struct Side {
    host: Host,
    dies: Option<tokio::runtime::Runtime>,
}

impl Side {
    async fn starts(line: &Line, at: u8, keys: Arc<Memory>, dir: tempfile::TempDir) -> Self {
        let serves = move |device: Device, dir: tempfile::TempDir| {
            let door = device.managed(dir.path());
            Host::in_folder(device, ["a", "b"][at as usize], dir, door)
        };
        let Line::Real(book) = line else {
            return Self { host: serves(line.bind(at, keys).await, dir), dies: None };
        };
        let own = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a thread");
        let line = Line::Real(book.clone());
        let host = own.spawn(async move { serves(line.bind(at, keys).await, dir) }).await.expect("it starts");
        Self { host, dies: Some(own) }
    }

    /// Its folder stays. `cut`: from now on nobody hears of it.
    async fn ends(self, how: End, cut: impl FnOnce()) -> tempfile::TempDir {
        let Host { device, engine, dir } = self.host;
        if how == End::Stops {
            let stream = nova_link::Road::dial(&nova_link::Local::of(dir.path()).expect("local")).await.expect("there");
            let (mut ear, line, send) = nova_link::open(stream);
            let it = nova_model::MakeRoom { program: String::new(), now: true, idle: false, stops: true };
            line.send(nova_link::Out::words(&it).expect("words"));
            tokio::select! {
                said = ear.next::<nova_model::Stays>() => assert_eq!(said.expect("a word"), nova_model::Stays::Leaves),
                _ = send => panic!("the line ended before the engine said anything"),
            }
            sleep(Duration::from_millis(100)).await;
        }
        if how != End::Closes {
            cut();
            if let Some(own) = self.dies {
                own.shutdown_background();
                return dir;
            }
        }
        engine.abort();
        let _ = engine.await;
        device.close().await;
        dir
    }
}

/// Lets somebody at `from` work on `to`.
async fn joins(from: &Host, to: &Host, salt: u128) -> Window {
    let offer = to.device.invite().await.expect("offer");
    let control = nova_road::Control::of(from.dir.path()).expect("local control");
    let paired = control.pair(offer.link(), offer.digits()).await.expect("pair");
    let mut it = Window::new(control.road(paired), Saved::new(), salt);
    it.until(|w| w.listed && w.agents).await.expect("list");
    it
}

/// All windows go on, until all of them are ready or the time is over. When each one was.
async fn until(windows: &mut [Window], long: Duration, ready: impl Fn(usize, &Window) -> bool) -> Vec<Option<Instant>> {
    let one = async |n: usize, w: Option<&mut Window>| match w {
        Some(w) => timeout(long, w.until(|w| ready(n, w))).await.is_ok_and(|it| it.is_ok()).then(Instant::now),
        None => None,
    };
    let many = windows.len();
    let mut all = windows.iter_mut();
    let (first, second) = (all.next(), all.next());
    let (first, second) = tokio::join!(one(0, first), one(1, second));
    [first, second][..many].to_vec()
}

/// How many packets go in ten minutes in which nobody does anything.
async fn at_rest(line: &Line, windows: &mut [Window]) -> usize {
    let Line::Made(net) = line else { return 0 };
    let never = |_: usize, _: &Window| false;
    until(windows, Duration::from_secs(60), never).await;
    let before = net.count().packets;
    until(windows, Duration::from_secs(600), never).await;
    net.count().packets - before
}

/// For each of the windows how long it took, counted from when the one that was away is there. `quiet`: how much goes at rest,
/// before and after.
async fn back_after(line: Line, rests: u64, away: Away, mut quiet: Option<&mut Vec<usize>>) -> Vec<Option<Duration>> {
    let keys = [Memory::new(), Memory::new()];
    let mut hosts = vec![];
    for at in [0, 1] {
        let dir = tempfile::tempdir().expect("engine folder");
        let it = Side::starts(&line, at, keys[at as usize].clone(), dir).await;
        let mut here = Window::new(nova_link::Local::of(it.host.dir.path()).expect("local"), Saved::new(), 9);
        here.until(|w| w.listed && w.agents).await.expect("host started");
        hosts.push(it);
    }
    let mut windows = vec![joins(&hosts[1].host, &hosts[0].host, 1).await];
    if away.both {
        windows.push(joins(&hosts[0].host, &hosts[1].host, 2).await);
    }
    let never = |_: usize, _: &Window| false;
    // Whatever the start still does has come to rest.
    until(&mut windows, Duration::from_secs(rests), never).await;
    if let Some(quiet) = &mut quiet {
        quiet.push(at_rest(&line, &mut windows).await);
    }

    let cuts = |it: bool| match &line {
        Line::Made(net) if it => net.cut(),
        Line::Made(net) => net.restore(),
        Line::Real(_) => {}
    };
    let at = usize::from(!away.first);
    let mut gone = None;
    if away.how != End::Sleeps {
        gone = Some(hosts.remove(at).ends(away.how, || cuts(true)).await);
    }
    cuts(true);
    until(&mut windows, Duration::from_secs(away.secs), never).await;
    cuts(false);
    let since = Instant::now();
    let before: Vec<_> = windows.iter().map(|w| w.welcomes).collect();
    let ends = gone.is_some();
    // It is at its new address from the first moment on.
    if away.moved
        && let Line::Made(net) = &line
    {
        net.move_node(at as u8);
    }
    if let Some(dir) = gone {
        hosts.insert(at, Side::starts(&line, at as u8, keys[at].clone(), dir).await);
    }
    if away.how == End::Sleeps {
        // The kit says so when a real network is back. Of a made-up one it knows nothing.
        let device = hosts[at].host.device.clone();
        tokio::spawn(async move { device.comes_back().await });
    }
    // What is new on each of them says whether the line is alive: one that broke for nobody has no new welcome.
    let mut news = vec![];
    for (n, host) in hosts.iter().enumerate().take(windows.len()) {
        let mut here =
            Window::new(nova_link::Local::of(host.host.dir.path()).expect("local"), Saved::new(), 20 + n as u128);
        here.until(|w| w.listed && w.agents).await.expect("host is there");
        let id = here.desk.new_tab(Strip::Agent);
        here.say(id, "say news").expect("a press");
        here.until(|w| w.has(id, "news")).await.expect("news here");
        news.push(id);
    }
    let took = until(&mut windows, Duration::from_secs(60), |n, w| {
        (!ends || w.welcomes > before[n]) && w.here() && w.desk.thing(news[n]).is_some()
    });
    let took = took.await.into_iter().map(|it| it.map(|it| it - since)).collect();
    if let Some(quiet) = &mut quiet {
        quiet.push(at_rest(&line, &mut windows).await);
    }
    for it in hosts {
        it.ends(End::Dies, || ()).await;
    }
    took
}

/// Not a second longer, in every case of this storm.
const SOON: Duration = Duration::from_secs(3);

fn storm(hows: &[End]) {
    let seeds: u64 = std::env::var("SEEDS").map_or(1, |it| it.parse().expect("a number"));
    let bools = [true, false];
    let mut late = vec![];
    let mut many = 0;
    for (n, secs) in [0, 2, 30, 300].into_iter().enumerate() {
        for (m, how) in hows.iter().enumerate() {
            for (k, first) in bools.into_iter().enumerate() {
                for (j, moved) in bools.into_iter().enumerate() {
                    for (both, relay) in [(true, false), (false, false), (true, true), (false, true)] {
                        let away = Away { first, how: *how, moved, both, relay, secs };
                        // At once: what the other one still does about the end meets the new beginning.
                        for seed in 0..seeds * if secs == 0 && !relay { 6 } else { 1 } {
                            many += 1;
                            let seed = seed * 97 + (n * 31 + m * 13 + k * 5 + j * 3) as u64;
                            let took = one(seed, false, away, None);
                            if took.iter().any(|it| it.is_none_or(|it| it > SOON)) {
                                late.push(format!("{seed} {away:?}: {}", says(&took)));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(late.is_empty(), "{} of {many} are found late:\n{}", late.len(), late.join("\n"));
}

/// Each start has another port, so another address. The line that the other one had opened was held by nobody, and kept
/// every new call at the old address.
#[test]
fn a_computer_whose_engine_starts_anew_is_found_again_from_both_sides() {
    storm(&[End::Dies]);
}

#[test]
fn a_computer_whose_engine_was_stopped_is_found_again_from_both_sides() {
    storm(&[End::Stops]);
}

#[test]
fn a_computer_whose_engine_said_goodbye_is_found_again_from_both_sides() {
    storm(&[End::Closes]);
}

/// What goes over the line in ten minutes in which nobody does anything, before one of them was away and after.
/// Calls that find nobody would go on for ever: with those it was more than twice as much.
#[test]
fn whoever_was_found_again_is_as_quiet_as_before() {
    for how in [End::Sleeps, End::Dies, End::Stops] {
        let away = Away { first: true, how, moved: true, both: true, relay: false, secs: 30 };
        let mut quiet = vec![];
        one(7, false, away, Some(&mut quiet));
        println!("{how:?}: {quiet:?} packets, before and after");
        assert!(quiet[1] <= quiet[0] * 3 / 2, "busier after it was found again: {how:?} {quiet:?}");
    }
}

/// Nothing ended there, so nothing begins anew: only its network went and is back.
#[test]
fn a_computer_that_slept_is_found_again_from_both_sides() {
    storm(&[End::Sleeps]);
}

#[test]
#[ignore = "a measurement"]
fn how_long_until_it_is_found() {
    let set = |name: &str, or: &str| std::env::var(name).unwrap_or(or.into());
    let seeds: u64 = set("SEEDS", "4").parse().expect("a number");
    let real = set("REAL", "") == "1";
    let bools = |name| match &*set(name, "") {
        "1" => vec![true],
        "0" => vec![false],
        _ => vec![true, false],
    };
    for secs in set("SECS", "2,30,300").split(',').map(|it| it.parse::<u64>().expect("seconds")) {
        for both in bools("BOTH") {
            for how in [End::Sleeps, End::Dies, End::Stops, End::Closes] {
                for first in bools("FIRST") {
                    for moved in bools("MOVED") {
                        let away = Away { first, how, moved, both, relay: set("RELAY", "") == "1", secs };
                        let all: Vec<_> = (0..seeds).map(|seed| says(&one(seed, real, away, None))).collect();
                        println!("{away:?}: {}", all.join(" "));
                    }
                }
            }
        }
    }
}

fn one(seed: u64, real: bool, away: Away, quiet: Option<&mut Vec<usize>>) -> Vec<Option<Duration>> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(!real).build();
    runtime.expect("a runtime").block_on(async {
        let line = if real {
            Line::Real(MemoryLookup::new())
        } else {
            let router = if away.relay { Router::NoUdp } else { Router::Open };
            let net = Net::new(seed, Day { router: [router; 2], ..clear() });
            Line::Made(net)
        };
        back_after(line, if real { 2 } else { 20 + seed % 7 }, away, quiet).await
    })
}

fn says(took: &[Option<Duration>]) -> String {
    let all = took.iter().map(|it| it.map_or("never".into(), |it| format!("{:.1}", it.as_secs_f64())));
    all.collect::<Vec<_>>().join("/")
}

#[path = "found_read.rs"]
mod read;
