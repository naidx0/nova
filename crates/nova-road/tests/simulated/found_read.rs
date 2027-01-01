//! Read by somebody who did not build it: what the new questions cost, and whether they ever end a line that is good.
use super::*;

/// Two computers, and `windows` of each of them that work on the other one. The first one stays at 0.
struct Pair {
    net: Net,
    hosts: Vec<Side>,
    windows: Vec<Window>,
}

impl Pair {
    async fn new(seed: u64, day: Day, each: usize, both: bool) -> Self {
        let net = Net::new(seed, day);
        let line = Line::Made(net.clone());
        let mut hosts = vec![];
        for at in [0, 1] {
            let it = Side::starts(&line, at, Memory::new(), tempfile::tempdir().expect("engine folder")).await;
            let mut here = Window::new(nova_link::Local::of(it.host.dir.path()).expect("local"), Saved::new(), 9);
            here.until(|w| w.listed && w.agents).await.expect("host started");
            hosts.push(it);
        }
        let mut windows = vec![];
        for (from, to) in [(1, 0), (0, 1)].into_iter().take(1 + usize::from(both)) {
            windows.push(joins(&hosts[from].host, &hosts[to].host, 30 + from as u128).await);
            let id = hosts[to].host.device.id();
            for n in 1..each {
                let control = nova_road::Control::of(hosts[from].host.dir.path()).expect("local control");
                let mut it = Window::new(control.road(id), Saved::new(), 40 + (10 * from + n) as u128);
                it.until(|w| w.listed && w.agents).await.expect("one more window");
                windows.push(it);
            }
        }
        let mut it = Self { net, hosts, windows };
        it.goes(20_000).await;
        it
    }

    /// Everybody goes on for so long, in ms. How long each window was without its computer, as the window sees it.
    async fn goes(&mut self, ms: u64) -> Vec<Duration> {
        let until = Instant::now() + Duration::from_millis(ms);
        let mut all = tokio::task::JoinSet::new();
        for (n, mut w) in self.windows.drain(..).enumerate() {
            all.spawn_local(async move { (n, without(&mut w, until).await, w) });
        }
        let mut all = all.join_all().await;
        all.sort_by_key(|it| it.0);
        let (gone, windows) = all.into_iter().map(|(_, gone, w)| (gone, w)).unzip();
        self.windows = windows;
        gone
    }

    fn welcomes(&self) -> Vec<usize> {
        self.windows.iter().map(|w| w.welcomes).collect()
    }
}

/// How long this window was without its computer until then, as it sees that itself.
async fn without(w: &mut Window, until: Instant) -> Duration {
    let mut gone = Duration::ZERO;
    loop {
        let (here, since) = (w.here(), Instant::now());
        let left = until.saturating_duration_since(since);
        let ended = timeout(left, w.until(|w| w.here() != here)).await.is_err();
        gone += if here { Duration::ZERO } else { since.elapsed() };
        if ended || Instant::now() >= until {
            return gone;
        }
    }
}

fn runs<T>(does: impl Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build();
    tokio::task::LocalSet::new().block_on(&runtime.expect("a runtime"), does)
}

/// The same line, only slower from one moment to the next: from the cable to the telephone, or a radio that wakes up. All of it
/// arrives. The other computer says that it is in a network again, and that is no reason to begin anew.
#[test]
fn a_line_that_only_became_slower_is_not_closed_as_a_dead_one() {
    let (mut ended, mut alone) = (vec![], std::collections::HashSet::new());
    for both in [false, true] {
        for delay in [5, 50, 100, 200, 300] {
            for comes in [false, true] {
                let (before, after, gone) = runs(async {
                    let mut it = Pair::new(3, Day { delay: 1, ..clear() }, 1, both).await;
                    it.net.fixed(delay);
                    let before = it.welcomes();
                    if comes {
                        let device = it.hosts[0].host.device.clone();
                        tokio::spawn(async move { device.comes_back().await });
                    }
                    let gone = it.goes(20_000).await;
                    (before, it.welcomes(), gone)
                });
                println!(
                    "both {both}, {delay} ms each way, comes back {comes}: {before:?} -> {after:?}, without {gone:?}"
                );
                // What ends by itself, without the word, is not counted here.
                if before == after {
                    alone.insert((both, delay));
                } else if alone.contains(&(both, delay)) {
                    ended.push((both, delay));
                }
            }
        }
    }
    assert!(ended.is_empty(), "good lines were closed: {ended:?}");
}

/// The network is there, and the first packets still get lost: an address before there is a way. Nothing else ended.
#[test]
fn a_network_that_needs_a_moment_ends_no_line() {
    let (mut ended, mut alone) = (vec![], std::collections::HashSet::new());
    for both in [false, true] {
        for moment in [50, 100, 200, 300] {
            for comes in [false, true] {
                let (before, after, gone) = runs(async {
                    let mut it = Pair::new(5, clear(), 1, both).await;
                    let before = it.welcomes();
                    it.net.cut();
                    if comes {
                        let device = it.hosts[0].host.device.clone();
                        tokio::spawn(async move { device.comes_back().await });
                    }
                    it.goes(moment).await;
                    it.net.restore();
                    let gone = it.goes(20_000).await;
                    (before, it.welcomes(), gone)
                });
                println!(
                    "both {both}, after {moment} ms, comes back {comes}: {before:?} -> {after:?}, without {gone:?}"
                );
                // What ends by itself, without the word, is not counted here.
                if before == after {
                    alone.insert((both, moment));
                } else if alone.contains(&(both, moment)) {
                    ended.push((both, moment));
                }
            }
        }
    }
    assert!(ended.is_empty(), "good lines were closed: {ended:?}");
}

/// What one more word "I am there" costs when nothing was wrong, with the other computer there, and with it off.
#[test]
fn what_one_change_of_address_costs() {
    for off in [false, true] {
        for both in [false, true] {
            let (rest, costs, again) = runs(async {
                let mut it = Pair::new(7, clear(), 1, both).await;
                if off {
                    let gone = it.hosts.pop().expect("the second one");
                    drop(it.windows.drain(..1));
                    gone.ends(End::Dies, || ()).await;
                    it.goes(120_000).await;
                }
                let before = it.net.count().packets;
                it.goes(60_000).await;
                let rest = it.net.count().packets - before;
                let (before, had) = (it.net.count().packets, it.welcomes());
                let device = it.hosts[0].host.device.clone();
                tokio::spawn(async move { device.comes_back().await });
                it.goes(60_000).await;
                (rest, it.net.count().packets - before, (had, it.welcomes()))
            });
            println!(
                "other one off {off}, both {both}: a minute at rest {rest}, with one change {costs}, welcomes {again:?}"
            );
        }
    }
}

/// Several windows on both sides call at the same time. None of them may close the line that another one just got.
#[test]
fn several_windows_on_both_sides_find_each_other_again() {
    let seeds: u64 = std::env::var("SEEDS").map_or(2, |it| it.parse().expect("a number"));
    let (mut late, mut worst, mut many) = (vec![], Duration::ZERO, 0);
    for delay in [1, 100, 300] {
        for each in [1, 3] {
            for short in [true, false] {
                for seed in 0..seeds {
                    many += 1;
                    let (took, more) = runs(async {
                        let mut it = Pair::new(seed * 31 + 11, Day { delay, ..clear() }, each, true).await;
                        let line = Line::Made(it.net.clone());
                        let had = it.welcomes();
                        if short {
                            // Away for a moment, and back at another address.
                            it.net.cut();
                            it.goes(3_000).await;
                            it.net.restore();
                            it.net.move_node(0);
                        } else {
                            it.net.cut();
                            it.goes(40_000).await;
                            it.net.restore();
                        }
                        drop(line);
                        let since = Instant::now();
                        let device = it.hosts[0].host.device.clone();
                        tokio::spawn(async move { device.comes_back().await });
                        let mut took = None;
                        for _ in 0..120 {
                            it.goes(500).await;
                            if it.windows.iter().all(|w| w.here()) {
                                took = Some(since.elapsed());
                                break;
                            }
                        }
                        it.goes(20_000).await;
                        let more: Vec<_> = it.welcomes().iter().zip(had).map(|(now, had)| now - had).collect();
                        (took, more)
                    });
                    println!("{delay} ms, {each} each, short {short}, seed {seed}: {took:?}, new welcomes {more:?}");
                    worst = worst.max(took.unwrap_or(Duration::MAX));
                    if took.is_none_or(|it| it > Duration::from_secs(15)) || more.iter().any(|it| *it > 2) {
                        late.push((delay, each, short, seed, took, more));
                    }
                }
            }
        }
    }
    println!("{many} storms, the slowest {worst:?}");
    assert!(late.is_empty(), "{} of {many}: {late:#?}", late.len());
}

/// An answer runs and somebody presses Send in the moment in which the line is asked. All words come, and each once.
#[test]
fn what_is_said_while_a_line_is_asked_arrives_once() {
    let mut wrong = vec![];
    for delay in [1, 100, 200] {
        for wait in [0, 60, 149, 151, 250, 400] {
            let (said, has, log) = runs(async {
                let mut it = Pair::new(9, Day { delay: 1, ..clear() }, 1, true).await;
                let id = it.windows[0].desk.new_tab(Strip::Agent);
                it.windows[0].say(id, "type 400").expect("a press");
                it.goes(1_000).await;
                it.net.fixed(delay);
                let device = it.hosts[0].host.device.clone();
                tokio::spawn(async move { device.comes_back().await });
                it.goes(wait).await;
                it.windows[0].say(id, "say after").expect("a press");
                it.goes(120_000).await;
                let all = (1..=400).fold(String::from("Typing:"), |s, n| s + &format!(" {n}"));
                let w = &it.windows[0];
                (w.welcomes, [w.has(id, &all), w.has(id, "after")], it.hosts[0].host.log())
            });
            let times = log.lines().filter(|it| it.contains("say after")).count();
            println!("{delay} ms, pressed after {wait}: welcomes {said}, words {has:?}, asked {times}");
            if has != [true, true] || times != 1 {
                wrong.push((delay, wait, has, times));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Behind some routers the address outside changes with every look, twice or three times a minute, and nothing else does. The
/// kit gives each of these as a new address.
#[test]
fn a_router_that_gives_a_new_port_each_time_makes_nobody_busy() {
    let mut seen = vec![];
    for often in [0, 23] {
        let (packets, welcomes) = runs(async {
            let mut it = Pair::new(13, clear(), 1, true).await;
            it.goes(60_000).await;
            let before = it.net.count().packets;
            for _ in 0..26 {
                if often > 0 {
                    let device = it.hosts[0].host.device.clone();
                    tokio::spawn(async move { device.comes_back().await });
                }
                it.goes(23_000).await;
            }
            (it.net.count().packets - before, it.welcomes())
        });
        println!("a new address every {often} s: {packets} packets in ten minutes, welcomes {welcomes:?}");
        seen.push(packets);
    }
    assert!(seen[1] <= seen[0] * 3 / 2, "{seen:?}");
}

/// A lid is shut: this computer says goodbye, and then its networks go one after the other, each a new address. The word
/// "I am there" that a new address sends may not take the goodbye back.
#[test]
fn a_goodbye_stays_one_when_the_network_goes_piece_by_piece() {
    let mut wrong = vec![];
    for changes in [false, true] {
        let known = runs(async {
            let mut it = Pair::new(17, clear(), 1, false).await;
            let device = it.hosts[0].host.device.clone();
            device.leaves();
            it.goes(50).await;
            if changes {
                let device = device.clone();
                tokio::spawn(async move { device.comes_back().await });
            }
            it.goes(150).await;
            it.net.cut();
            let control = nova_road::Control::of(it.hosts[1].host.dir.path()).expect("local control");
            let road = control.road(device.id());
            let asked = Instant::now();
            timeout(Duration::from_secs(300), nova_link::Road::gone(&road)).await.is_ok().then(|| asked.elapsed())
        });
        println!("an address changes after the goodbye {changes}: known to be away after {known:?}");
        if known.is_none_or(|it| it > Duration::from_secs(2)) {
            wrong.push((changes, known));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
