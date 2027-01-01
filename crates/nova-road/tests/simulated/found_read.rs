//! By somebody who did not build it: the new questions never end a line that is good.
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
