//! How often is a computer called away that is awake? What happens in real life goes over a real pair of devices and a real
//! engine, and every moment is counted in which the window says that the other one is away although it is not.
//!
//! `NOVA_PICTURES=<folder>` keeps what was counted, a line for each kind of day.
use super::{
    devices::Devices,
    net::{Day, Net},
    play::{check_log, clear, kill, start},
    window::Window,
};
use nova_desk::Reach;
use nova_link::{Out, Road, open, until_known};
use nova_model::afar::{Between, Helps, Looked};
use std::time::Duration;
use tokio::{
    task::JoinSet,
    time::{Instant, advance, timeout, timeout_at},
};

/// What an agent's question gets, `ASK` in `nova-host/src/tools/afar.rs`.
const ASK: Duration = Duration::from_secs(3);
/// Who comes from sleep is there again within this time.
const WAKES: Duration = Duration::from_secs(1);
const SEEDS: u64 = 3;

#[derive(Clone, Copy)]
enum It {
    /// Nothing happens, for so many seconds.
    Quiet(u64),
    /// One of the two is so busy that nothing of it runs.
    Busy(u64),
    /// Nothing at all runs on either, and all clocks are later at once.
    Hangs(u64),
    /// Nothing gets through, and both are awake: a relay that restarts, a VPN that comes up.
    NoWay(u64),
    /// The lid of one of them is shut. Nothing said meanwhile is wrong.
    Shut(u64),
    /// Another address: 0 is the other computer, 1 this one.
    Moves(u8),
    /// The window opens anew while the net of this computer comes up for so many seconds.
    Opens(u64),
}
use It::*;

#[derive(Default)]
struct Count {
    hours: f64,
    said: usize,
    wrong: Duration,
    longest: Duration,
    asked: usize,
    refused: usize,
    lost: usize,
}

struct Days<'a> {
    net: &'a Net,
    devices: &'a Devices,
    far: Window,
    count: Count,
    /// Asks as an agent does, every five seconds. In rounds of their own: each question is a line, and could hold up another.
    agent: Option<Instant>,
    asks: JoinSet<bool>,
    asleep: bool,
    /// When it was awake again. It has a second to be there.
    woke: Option<Instant>,
    /// How often the window was opened.
    opened: u128,
    /// Since when the window says away of one that is awake.
    since: Option<Instant>,
}

/// One look as `start` does it for an agent.
async fn looks(road: nova_road::Road) -> bool {
    let road = &road;
    let once = || async move {
        let (mut ear, line, send) = open(road.dial().await.ok()?);
        line.send(
            Out::words(&Between::Helpers(Helps::Look {
                repo: None,
                stands: false,
                room_for: None,
                takes: None,
                arrives: None,
            }))
            .ok()?,
        );
        tokio::select! {
            _ = send => None,
            it = ear.next::<Looked>() => it.ok(),
        }
    };
    until_known(road, ASK, 15 * ASK, once).await.is_ok()
}

impl Days<'_> {
    fn sees(&mut self) {
        let away = self.far.desk.computers().first().is_some_and(|it| it.reach == Reach::Away);
        if away && !self.asleep && self.woke.is_none_or(|at| at.elapsed() >= WAKES) {
            if self.since.is_none() {
                self.count.said += 1;
                self.since = Some(Instant::now());
            }
        } else if let Some(at) = self.since.take() {
            self.count.wrong += at.elapsed();
            self.count.longest = self.count.longest.max(at.elapsed());
        }
    }

    async fn passes(&mut self, time: Duration) {
        let end = Instant::now() + time;
        self.sees();
        while Instant::now() < end {
            let mut until = end;
            if let Some(next) = &mut self.agent {
                if *next <= Instant::now() {
                    *next = Instant::now() + Duration::from_secs(5);
                    if !self.asleep {
                        self.count.asked += 1;
                        let road = self.devices.window.road(self.devices.host.id()).expect("paired");
                        self.asks.spawn(looks(road));
                    }
                }
                until = until.min(*next);
            }
            if let Some(at) = self.woke.map(|at| at + WAKES).filter(|at| *at > Instant::now()) {
                until = until.min(at);
            }
            if let Ok(step) = timeout_at(until, self.far.step()).await {
                step.expect("what comes is in order and once");
            }
            self.sees();
        }
        if !self.asleep {
            self.count.hours += time.as_secs_f64() / 3600.0;
        }
    }

    async fn lives(&mut self, it: It) {
        let secs = Duration::from_secs;
        match it {
            Quiet(s) => self.passes(secs(s)).await,
            Busy(s) => {
                self.net.hold(secs(s));
                self.passes(secs(s)).await;
            }
            Hangs(s) => advance(secs(s)).await,
            NoWay(s) => {
                self.net.cut();
                self.passes(secs(s)).await;
                self.net.restore();
            }
            Shut(s) => {
                self.asleep = true;
                self.devices.host.leaves();
                self.passes(Duration::from_millis(200)).await;
                self.net.cut();
                self.passes(secs(s)).await;
                self.asleep = false;
                self.net.restore();
                self.woke = Some(Instant::now());
                let host = self.devices.host.clone();
                tokio::spawn(async move { host.back().await });
            }
            Moves(at) => self.net.move_node(at),
            Opens(s) => {
                self.net.cut();
                let saved = std::mem::take(&mut self.far.saved);
                // Two windows of the same salt give the same ids.
                self.opened += 1;
                self.far = self.devices.open(saved, 5 + self.opened).expect("the window opens");
                self.far.flush().expect("it asks");
                self.passes(secs(s)).await;
                self.net.restore();
            }
        }
    }
}

async fn plays(seed: u64, day: &Day, all: &[It], agent: bool, forgets: bool) -> Count {
    let dir = tempfile::tempdir().expect("private folder");
    let net = Net::new(seed, day.clone());
    let devices = Devices::new(&net).await.expect("devices");
    let engine = start(dir.path(), &devices);
    // A computer that wakes calls the others, as it does with a real one behind each window.
    let _door = devices.window.door();
    let mut far = devices.pair().await.expect("pair");
    far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
    if forgets {
        net.forgets(1, Duration::from_secs(30));
    }
    let thread = far.desk.new_tab(nova_desk::Strip::Agent);
    let agent = agent.then(Instant::now);
    let mut days = Days {
        net: &net,
        devices: &devices,
        far,
        count: Count::default(),
        agent,
        asks: JoinSet::new(),
        asleep: false,
        woke: None,
        opened: 0,
        since: None,
    };
    let mut said = vec![];
    for it in all {
        days.passes(Duration::from_secs(20)).await;
        // The person writes just before it happens, so that it has to survive that.
        let words = format!("say {}", said.len());
        days.far.say(thread, &words).expect("the person writes");
        said.push(words);
        days.lives(*it).await;
        days.passes(Duration::from_secs(60)).await;
    }
    // What was said long ago has to be there by now, once each and in order.
    let last = format!("{}", said.len() - 1);
    let _ = timeout(Duration::from_secs(120), days.far.until(|w| w.has(thread, &last))).await;
    days.sees();
    let said: Vec<_> = said.iter().map(String::as_str).collect();
    days.count.lost = usize::from(check_log(dir.path(), &said).is_err());
    while let Some(came) = days.asks.join_next().await {
        days.count.refused += usize::from(!came.expect("a look"));
    }
    kill(engine).await;
    days.count
}

/// All of one kind of day, with the window alone and once more with an agent that asks.
async fn never_away(name: &str, day: Day, all: &[It], forgets: bool) {
    let mut sum = Count::default();
    for seed in 0..SEEDS {
        for agent in [false, true] {
            let it = plays(41 + seed, &day, all, agent, forgets).await;
            sum.asked += it.asked;
            sum.refused += it.refused;
            sum.lost += it.lost;
            if !agent {
                sum.hours += it.hours;
                sum.said += it.said;
                sum.wrong += it.wrong;
                sum.longest = sum.longest.max(it.longest);
            }
        }
    }
    let line = format!(
        "{name} | {:.1} h | {} times | {:.1} s in all | {:.1} s at most | {} of {} questions refused | {} rounds lost words",
        sum.hours,
        sum.said,
        sum.wrong.as_secs_f64(),
        sum.longest.as_secs_f64(),
        sum.refused,
        sum.asked,
        sum.lost
    );
    eprintln!("COUNT {line}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.txt")), line.clone() + "\n").expect("kept");
    }
    assert_eq!((sum.said, sum.refused, sum.lost), (0, 0, 0), "called away while awake: {line}");
}

macro_rules! days {
    ($($name:ident: $day:expr, $all:expr, $forgets:expr;)*) => {$(
        #[tokio::test(start_paused = true)]
        async fn $name() {
            never_away(stringify!($name), $day, &$all, $forgets).await;
        }
    )*};
}

fn far_away() -> Day {
    Day { delay: 40, loss: 20, relay: Some(35), ..clear() }
}

days! {
    half_an_hour_of_nothing: clear(), [Quiet(1800)], false;
    a_computer_busy_for_3_seconds: clear(), [Busy(3); 5], false;
    a_computer_busy_for_8_seconds: clear(), [Busy(8); 5], false;
    a_computer_busy_for_20_seconds: clear(), [Busy(20); 5], false;
    all_hangs_for_10_seconds: clear(), [Hangs(10); 5], false;
    a_lid_shut_for_5_seconds: clear(), [Shut(5); 5], false;
    a_lid_shut_for_a_minute: clear(), [Shut(60); 5], false;
    a_lid_shut_for_an_hour: clear(), [Shut(3600); 2], false;
    this_computer_in_another_net: clear(), [Moves(1); 5], false;
    the_other_computer_in_another_net: clear(), [Moves(0); 5], false;
    a_vpn_comes_up: clear(), [NoWay(4), Moves(1), NoWay(4), Moves(0)], false;
    a_relay_goes_away_for_20_seconds: clear(), [NoWay(20); 5], false;
    a_router_that_forgets_after_30_seconds: clear(), [Quiet(600)], true;
    a_fifth_of_all_is_lost: far_away(), [Quiet(1800)], false;
    the_window_opens_while_the_net_comes_up: clear(), [Opens(3); 5], false;
}

/// The count has to see the real thing: nobody is there for a minute, and that is said.
#[tokio::test(start_paused = true)]
async fn one_that_sleeps_is_called_away() {
    let dir = tempfile::tempdir().expect("private folder");
    let net = Net::new(7, clear());
    let devices = Devices::new(&net).await.expect("devices");
    let engine = start(dir.path(), &devices);
    let mut far = devices.pair().await.expect("pair");
    far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
    net.cut();
    let is_away = |w: &Window| w.desk.computers().first().is_some_and(|it| it.reach == Reach::Away);
    timeout(Duration::from_secs(120), far.until(is_away)).await.expect("in time").expect("away");
    assert!(!looks(devices.window.road(devices.host.id()).expect("paired")).await, "nobody can answer");
    drop(far);
    kill(engine).await;
}
