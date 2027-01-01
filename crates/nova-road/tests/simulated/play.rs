//! Play a day on one host with a window here and one over the road.
use super::{
    devices::Devices,
    net::{Day, Net, Router, SLOTS},
    window::{Gate, Result, Saved, Window},
};
use iroh::{Endpoint, SecretKey};
use nova_host::{Limits, Options, Pretend};
use nova_link::Local;
use nova_model::ThingId;
use std::{path::Path, sync::Arc, time::Duration};
use tokio::{
    task::{JoinHandle, yield_now},
    time::{Instant, advance, sleep, timeout},
};

const START: &str = "copper-mango-718";
const TYPE: &str = "type 64";
const AWAY: &str = "the new name";
const LAST: &str = "the other window was here";
const PART: &str = "type 48\nsleep 9999";
/// What Nova tells the agent when its engine ended in the middle of an answer and is there again.
const ON: &str = "Nova ended in the middle of this, and it goes on.\n\
    Look what is done already before you do any of it again. Do nothing a second time, and go on.";
/// What the pretend agent answers to that.
const WENT_ON: &str = "I went on";

// Each day runs on one thread. Keep just the operation name, never the day or its contents.
thread_local! {
    static STEP: std::cell::Cell<&'static str> = const { std::cell::Cell::new("start") };
}

pub fn step() -> &'static str {
    STEP.get()
}

pub type Engine = JoinHandle<std::result::Result<(), String>>;

pub fn start(dir: &Path, devices: &Devices) -> Engine {
    let options = Options {
        folder: dir.into(),
        name: "score".into(),
        limits: Limits::default(),
        agents: vec![Arc::new(Pretend { log: dir.join("pretend.log") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    tokio::spawn(nova_host::run_with_door(options, Some(Box::new(devices.host.door()))))
}

pub async fn kill(task: Engine) {
    task.abort();
    let _ = task.await;
    yield_now().await;
}

async fn local(dir: &Path) -> Result<Window> {
    let mut window = Window::new(Local::of(dir).map_err(|_| Gate::Lost)?, Saved::new(), 1);
    window.until(|w| w.listed && w.here() && w.agents).await?;
    Ok(window)
}

pub fn check_log(dir: &Path, scripts: &[&str]) -> Result<()> {
    let log = std::fs::read_to_string(dir.join("pretend.log")).map_err(|_| Gate::Lost)?;
    let lines: Vec<_> = log.lines().filter_map(|l| l.strip_prefix("say ")).collect();
    if lines.len() > scripts.len() {
        return Err(Gate::Act);
    }
    if lines.len() < scripts.len() {
        return Err(Gate::Lost);
    }
    if !lines.iter().zip(scripts).all(|(line, script)| *line == script.replace('\n', " / ")) {
        return Err(Gate::Order);
    }
    Ok(())
}

async fn stream(here: &mut Window, far: &mut Window, thing: ThingId) -> Result<()> {
    let expected = (1..=64).fold(String::from("Typing:"), |text, n| text + &format!(" {n}"));
    let byes = far.byes;
    here.say(thing, TYPE)?;
    let started = Instant::now();
    let came = tokio::try_join!(here.until(|w| w.has(thing, &expected)), far.until(|w| w.has(thing, &expected)));
    if came.is_err() || here.offsets != far.offsets {
        eprintln!(
            "grow after {:?}, local/other {}/{}, whole {}/{}, byes {}, welcomes {}, here {}",
            started.elapsed(),
            here.offsets.len(),
            far.offsets.len(),
            here.has(thing, &expected),
            far.has(thing, &expected),
            far.byes,
            far.welcomes,
            far.here()
        );
    }
    came?;
    // On the worst lines it breaks and comes back while the words come. What was said meanwhile then comes whole, and not
    // word by word: nothing is lost by that. As long as the line holds each word has to be there.
    let broke = far.byes > byes;
    if !broke && (far.offsets.is_empty() || far.offsets.len() < here.offsets.len()) {
        return Err(Gate::Lost);
    }
    let known =
        if broke { far.offsets.iter().all(|it| here.offsets.contains(it)) } else { far.offsets == here.offsets };
    if !known || here.view(thing) != far.view(thing) {
        return Err(Gate::Order);
    }
    // Who came back has all words a moment before its list is whole. Cut off in between, it would hear that list after the name
    // that is given meanwhile, and the old name in it is no fault.
    far.until(|w| w.listed && w.here()).await
}

/// A host kill during a live reply has to keep the last byte shown before it died.
async fn restart(host: Engine, dir: &Path, devices: &Devices, here: &mut Window, thing: ThingId) -> Result<Engine> {
    let before = here.pieces.len();
    here.say(thing, PART)?;
    here.until(|w| w.pieces.len() >= before + 5).await?;
    let displayed = here.view(thing);
    kill(host).await;
    let task = start(dir, devices);
    here.until(|w| w.byes > 0 && w.listed && w.here()).await?;
    if !here.view(thing).starts_with(&displayed) {
        return Err(Gate::Lost);
    }
    Ok(task)
}

async fn check_uninvited(devices: &Devices, visitor: Endpoint) -> Result<()> {
    let mut outsider = devices.outsider(visitor);
    outsider.until(|w| w.welcomes > 0 || w.byes > 0).await?;
    if outsider.welcomes > 0 || outsider.here() || outsider.listed || outsider.agents {
        return Err(Gate::Device);
    }
    Ok(())
}

async fn pair(devices: &Devices) -> Result<Window> {
    STEP.set("pair devices");
    devices.pair().await.inspect_err(|_| {
        let Devices { host, window, .. } = devices;
        STEP.set(if host.devices().is_ok_and(|list| list.iter().any(|p| p.id == window.id() && p.incoming)) {
            "confirm the grant"
        } else if window.pending().is_ok_and(|list| list.contains(&host.id())) {
            "save the grant"
        } else {
            "prepare the window"
        });
    })
}

pub async fn play(seed: u64, day: Day) -> Result<()> {
    STEP.set("start the host");
    let dir = tempfile::tempdir().map_err(|_| Gate::Lost)?;
    let dir = dir.path();
    let net = Net::new(seed, day.clone());
    let mut devices = Devices::new(&net).await?;
    let visitor = net.endpoint(2, SecretKey::generate()).await;
    let mut engine = start(dir, &devices);
    let mut here = local(dir).await?;
    let thing = here.desk.new_tab(nova_desk::Strip::Agent);
    let initial = format!("say {START}");
    here.say(thing, &initial)?;
    here.until(|w| w.has(thing, START)).await?;
    if !day.direct() && day.relay.is_none() {
        let _ = timeout(Duration::from_secs(1), visitor.connect(devices.host.id(), super::net::ALPN)).await;
        if net.count().dropped == 0 {
            return Err(Gate::Lost);
        }
        net.restore();
    }
    STEP.set("check an unpaired device");
    check_uninvited(&devices, visitor).await?;
    if net.count().readable {
        return Err(Gate::Plain);
    }

    let mut first = pair(&devices).await?;
    STEP.set("read the first list after pairing");
    first.until(|w| w.listed && w.here() && w.desk.thing(thing).is_some()).await?;
    drop(first);
    yield_now().await;

    STEP.set("reconnect a paired window");
    let mut far = devices.open(Saved::new(), 3)?;
    far.until(|w| w.listed && w.here() && w.desk.thing(thing).is_some()).await?;
    STEP.set("open the first session");
    far.open(thing).await?;
    STEP.set("stream words");
    stream(&mut here, &mut far, thing).await?;

    STEP.set("restart the host");
    net.cut();
    let cut = Instant::now();
    if seed % 4 == 1 {
        engine = restart(engine, dir, &devices, &mut here, thing).await?;
    }
    STEP.set("write from both windows");
    let missing = "the hours we missed ".repeat(48);
    let new_text = missing.trim_end();
    let made = format!("say {new_text}");
    let last = format!("say {LAST}");
    here.desk.rename(thing, AWAY);
    here.say(thing, &made)?;
    far.desk.time(if seed & 8 == 0 { 1_749_999_400_000 } else { 1_750_100_000_000 });
    far.say(thing, &last)?;
    here.until(|w| w.has(thing, new_text)).await?;
    STEP.set("restart the window");
    if seed.is_multiple_of(4) {
        let saved = std::mem::take(&mut far.saved);
        drop(far);
        devices.reboot(&net).await?;
        far = devices.open(saved, 4)?;
    }
    if seed % 4 != 2 {
        net.move_node((seed % 2) as u8);
    }
    let left = day.break_for.saturating_sub(cut.elapsed());
    if seed & 4 == 0 || left > Duration::from_secs(60) {
        advance(left).await;
    } else {
        sleep(left).await;
    }
    far.required = Some((thing, AWAY));
    STEP.set("refresh the list");
    net.restore();
    far.until(|w| w.here() && w.listed && w.desk.thing(thing).is_some_and(|t| t.name == AWAY)).await?;
    STEP.set("catch up the session");
    far.open(thing).await?;
    far.until(|w| w.has(thing, new_text)).await?;
    STEP.set("deliver the pending act");
    tokio::try_join!(here.until(|w| w.has(thing, LAST)), far.until(|w| w.has(thing, LAST)))?;

    let cut = seed % 4 == 1;
    let mut acts = vec![initial.as_str(), TYPE];
    if cut {
        // It goes on by itself, once, and before all that is said afterwards.
        acts.extend([PART, ON]);
    }
    acts.extend([made.as_str(), last.as_str()]);
    STEP.set("check acts and transcripts");
    check_log(dir, &acts)?;
    let mut a = here.view(thing);
    let b = far.view(thing);
    if a != b {
        return Err(if a.len() == b.len() { Gate::Order } else { Gate::Lost });
    }
    // Nobody said that it goes on, so it stands there as an answer behind the one that was cut off.
    if cut {
        acts.retain(|act| *act != ON);
        let at = acts.iter().position(|act| *act == PART).map_or(0, |at| at * 2 + 2);
        if a.get(at) != Some(&(false, WENT_ON.into())) {
            return Err(Gate::Lost);
        }
        a.remove(at);
    }
    if a.len() != acts.len() * 2 {
        return Err(Gate::Lost);
    }
    if !a.chunks(2).zip(acts).all(|it| matches!(it, ([(true, text), (false, _)], act) if text == act)) {
        return Err(Gate::Order);
    }
    if net.count().readable {
        return Err(Gate::Plain);
    }
    if net.count().peak > SLOTS {
        return Err(Gate::Memory);
    }
    STEP.set("close the session");
    kill(engine).await;
    Ok(())
}

pub fn clear() -> Day {
    Day {
        delay: 8,
        loss: 0,
        rate: 1_000_000_000,
        break_for: Duration::from_secs(3),
        router: [Router::NoUdp; 2],
        relay: Some(10),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// On the worst lines words can come whole after a break. Here nothing breaks, and each has to come by itself.
    #[tokio::test(start_paused = true)]
    async fn a_clear_day_brings_each_word_by_itself() {
        assert_eq!(play(2, clear()).await, Ok(()), "nothing is wrong");
    }

    /// `NOVA_DAYS="<first seed> <how many>"` plays more of the days that lose 27 of 100 packets and more, all over a relay.
    #[tokio::test(start_paused = true)]
    #[ignore = "by hand: its first day is one of those in devices.rs"]
    async fn the_worst_relay_days_finish() {
        let days = std::env::var("NOVA_DAYS").unwrap_or("181003 1".into());
        let (first, many) = days.split_once(' ').expect("first and how many");
        let many = many.parse().expect("how many");
        let bad = |day: &Day| !day.direct() && day.loss >= 27;
        let seeds = (first.parse::<u64>().expect("seed")..).filter(|seed| bad(&Day::new(*seed))).take(many);
        let mut missed = Vec::new();
        for seed in seeds {
            let start = tokio::time::Instant::now();
            if let Err(why) = play(seed, Day::new(seed)).await {
                eprintln!("missed {seed} {} {why:?} after {:?}", step(), start.elapsed());
                missed.push((seed, step(), why));
            }
        }
        assert!(missed.is_empty(), "{} of {many} days did not finish {missed:?}", missed.len());
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_reader_sees_the_last_word_shown_before_the_host_was_killed() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(1, clear());
        let devices = Devices::new(&net).await.expect("private devices");
        let host = start(dir.path(), &devices);
        let mut here = local(dir.path()).await.expect("first window");
        let thing = here.desk.new_tab(nova_desk::Strip::Agent);
        here.say(thing, PART).expect("write");
        here.until(|w| w.pieces.len() >= 5).await.expect("stream");
        let shown = here.view(thing);
        assert_eq!(shown.last().map(|row| row.1.as_str()), Some("Typing: 1 2 3 4 5"));
        kill(host).await;
        drop(here);
        let next = start(dir.path(), &devices);
        let mut fresh = local(dir.path()).await.expect("fresh window");
        fresh.open(thing).await.expect("read again");
        let mut read = fresh.view(thing);
        // What was cut off goes on by itself, and may have done so before this window looked.
        if read.len() > shown.len() && read.last().is_some_and(|it| *it == (false, WENT_ON.into())) {
            read.pop();
        }
        assert_eq!(read, shown);
        kill(next).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_short_cut_after_a_confirmed_turn_does_not_throw_away_the_live_stream() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(17, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
        sleep(Duration::from_secs(3)).await;
        let thread = far.desk.new_tab(nova_desk::Strip::Agent);
        far.say(thread, "say First").expect("first turn");
        far.until(|w| w.has(thread, "First")).await.expect("reply");
        net.cut();
        far.say(thread, "say Second").expect("second turn");
        sleep(Duration::from_millis(1600)).await;
        net.restore();
        far.until(|w| w.has(thread, "Second")).await.expect("second reply");
        assert!(net.count().dropped > 0);
        assert_eq!((far.byes, far.welcomes), (0, 1));
        check_log(dir.path(), &["say First", "say Second"]).expect("each turn once");
        kill(engine).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_reader_keeps_the_stream_through_a_brief_cut() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(17, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
        sleep(Duration::from_secs(3)).await;
        net.cut();
        sleep(Duration::from_millis(1600)).await;
        net.restore();
        let thread = far.desk.new_tab(nova_desk::Strip::Agent);
        far.say(thread, "say Back").expect("turn");
        far.until(|w| w.has(thread, "Back")).await.expect("reply");
        assert!(net.count().dropped > 0);
        assert_eq!((far.byes, far.welcomes), (0, 1));
        check_log(dir.path(), &["say Back"]).expect("one turn");
        kill(engine).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_reader_stays_on_a_distant_or_lossy_relay() {
        for (seed, delay, relay, loss) in [(17, 260, 10, 0), (17, 20, 15, 28), (19, 260, 10, 30)] {
            let dir = tempfile::tempdir().expect("private folder");
            let net = Net::new(seed, Day { delay, loss, relay: Some(relay), ..clear() });
            let devices = Devices::new(&net).await.expect("devices");
            let engine = start(dir.path(), &devices);
            let mut far = devices.pair().await.expect("pair");
            far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
            sleep(Duration::from_secs(90)).await;
            let thread = far.desk.new_tab(nova_desk::Strip::Agent);
            far.say(thread, "say Still here").expect("turn");
            far.until(|w| w.has(thread, "Still here")).await.expect("reply");
            assert_eq!((far.byes, far.welcomes), (0, 1), "seed {seed} with a delay of {delay} lost a live line");
            check_log(dir.path(), &["say Still here"]).expect("one turn");
            kill(engine).await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_streaming_reader_stays_on_a_lossy_relay() {
        let dir = tempfile::tempdir().expect("private folder");
        let day = Day { delay: 240, loss: 30, relay: Some(75), ..clear() };
        let net = Net::new(17, day);
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut here = local(dir.path()).await.expect("local");
        let thing = here.desk.new_tab(nova_desk::Strip::Agent);
        here.say(thing, "say start").expect("initial");
        here.until(|w| w.has(thing, "start")).await.expect("initial reply");
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.desk.thing(thing).is_some()).await.expect("list");
        far.open(thing).await.expect("open");
        let body = "word ".repeat(8_000);
        for n in 1..=4 {
            let expected = format!("{n} {}", body.trim_end());
            here.say(thing, &format!("say {expected}")).expect("stream turn");
            tokio::try_join!(here.until(|w| w.has(thing, &expected)), far.until(|w| w.has(thing, &expected)))
                .expect("stream reply");
        }
        assert_eq!((far.byes, far.welcomes), (0, 1), "lost a live stream under heavy loss");
        kill(engine).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_incoming_project_cannot_confirm_a_press_in_the_other_direction() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(17, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut here = local(dir.path()).await.expect("local window");
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
        sleep(Duration::from_secs(3)).await;
        net.stop_sending(1);
        let sent = far.desk.make_project(0, "Orders", None);
        far.flush().expect("project over the road");
        sleep(Duration::from_millis(1600)).await;
        let incoming = here.desk.make_project(0, "Stock", None);
        here.flush().expect("local project");
        timeout(Duration::from_secs(5), async {
            far.until(|w| w.desk.projects().iter().any(|p| p.id == incoming)).await.expect("incoming project");
            assert!(far.here() && net.count().dropped > 0);
            far.until(|w| !w.here()).await.expect("away");
        })
        .await
        .expect("still Here on a one-way path");
        assert!(!here.desk.projects().iter().any(|p| p.id == sent));
        net.restore();
        timeout(Duration::from_secs(5), here.until(|w| w.desk.projects().iter().any(|p| p.id == sent)))
            .await
            .expect("missing project after return")
            .expect("host saved it");
        kill(engine).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_busy_list_cannot_keep_a_one_way_path_here() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(17, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut here = local(dir.path()).await.expect("local window");
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
        let arriving = here.desk.make_project(0, "Market", None);
        here.flush().expect("local project");
        far.until(|w| w.desk.projects().iter().any(|p| p.id == arriving)).await.expect("market");
        net.stop_sending(1);
        let sent = far.desk.make_project(0, "Orders", None);
        far.flush().expect("project over the road");
        // Two of them pass before anybody is told, for a line that is back by then.
        timeout(Duration::from_secs(7), async {
            for n in 1..=7 {
                sleep(Duration::from_millis(400)).await;
                let incoming = here.desk.make_project(0, &format!("Shop {n}"), None);
                here.flush().expect("local project");
                far.until(|w| !w.here() || w.desk.projects().iter().any(|p| p.id == incoming)).await.expect("list");
                if !far.here() {
                    break;
                }
            }
            far.until(|w| !w.here()).await.expect("away");
        })
        .await
        .expect("still Here while another window is busy");
        assert!(net.count().dropped > 0);
        assert!(!here.desk.projects().iter().any(|p| p.id == sent));
        net.restore();
        timeout(Duration::from_secs(5), here.until(|w| w.desk.projects().iter().any(|p| p.id == sent)))
            .await
            .expect("missing project after return")
            .expect("host saved it");
        kill(engine).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_reader_loses_here_when_nothing_can_get_back() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(123, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
        sleep(Duration::from_secs(9)).await;
        net.cut();
        timeout(Duration::from_secs(7), far.until(|w| !w.here())).await.expect("still Here").expect("away");
        assert_eq!(far.byes, 1);
        net.restore();
        timeout(Duration::from_secs(5), far.until(|w| w.listed && w.here())).await.expect("back").expect("list");
        assert_eq!(far.welcomes, 2);
        kill(engine).await;
    }

    /// Ordinary QUIC sends 89,576 bytes in a quiet hour, because both ends ask whether the other is there.
    #[tokio::test(start_paused = true)]
    async fn one_end_can_keep_a_quiet_connection_alive_for_both() {
        let dir = tempfile::tempdir().expect("private folder");
        let net = Net::new(123, clear());
        let devices = Devices::new(&net).await.expect("devices");
        let engine = start(dir.path(), &devices);
        let mut far = devices.pair().await.expect("pair");
        far.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
        sleep(Duration::from_secs(5)).await;
        let before = net.count().bytes;
        assert!(timeout(Duration::from_secs(3600), far.step()).await.is_err(), "nothing is said and nobody goes");
        let sent = net.count().bytes - before;
        assert!(sent > 0 && sent < 67_000, "{sent} bytes in a quiet hour");
        kill(engine).await;
    }
}

#[tokio::test(start_paused = true)]
async fn distinguish_three_cuts_inside_the_same_pairing_step() {
    let mut missed = Vec::new();
    let seed = 271735;
    for (stage, seconds) in [(0, 0), (0, 10), (1, 45), (2, 45), (0, 180), (1, 180), (2, 180)] {
        let dir = tempfile::tempdir().expect("test folder");
        let net = Net::new(seed, Day::new(seed));
        let devices = Devices::new(&net).await.expect("devices");
        let visitor = net.endpoint(2, SecretKey::generate()).await;
        let engine = start(dir.path(), &devices);
        let _here = local(dir.path()).await.expect("local");
        check_uninvited(&devices, visitor).await.expect("unpaired visitor");
        let Devices { host, window, .. } = &devices;
        let now = Instant::now();
        let interrupt = async {
            if seconds == 0 {
                return;
            }
            while (stage == 1 && window.pending().expect("pending").is_empty())
                || (stage == 2 && host.devices().expect("grants").is_empty())
            {
                sleep(Duration::from_millis(20)).await;
                assert!(now.elapsed() < Duration::from_secs(180), "did not reach stage {stage}");
            }
            net.cut();
            if seconds < 180 {
                sleep(Duration::from_secs(seconds)).await;
                net.restore();
            }
        };
        let ((), result) = tokio::join!(interrupt, pair(&devices));
        let pending = !window.pending().expect("pending").is_empty();
        let grants = host.devices().expect("grants").len();
        eprintln!(
            "day {seed} stage {stage} cut {seconds}s {:?} after {:?}, pending {pending}, grants {grants}, {}",
            result.as_ref().map(|_| ()),
            now.elapsed(),
            step()
        );
        if seconds < 180 {
            if result.is_err() || pending || grants != 1 {
                missed.push((stage, seconds));
            }
        } else {
            assert!(matches!(result, Err(Gate::Lost)));
            assert_eq!((pending, grants), (stage > 0, usize::from(stage == 2)));
            assert_eq!(now.elapsed(), Duration::from_secs(180));
            if step() != ["prepare the window", "save the grant", "confirm the grant"][stage] {
                missed.push((stage, seconds));
            }
            net.restore();
            if stage == 2 {
                window.resume_pair(host.id()).await.expect("confirm the saved grant");
                assert!(window.pending().expect("pending").is_empty());
                assert_eq!(host.devices().expect("grants").len(), 1);
            }
        }
        kill(engine).await;
    }
    assert!(missed.is_empty(), "missed stages and cuts {missed:?}");
}

/// Include all of the startup probes, also those that come after the list itself. Ordinary QUIC sends 22,396 bytes.
#[tokio::test(start_paused = true)]
async fn opening_a_short_list_spends_less_on_packet_size_probes() {
    let dir = tempfile::tempdir().expect("private folder");
    let net = Net::new(85, clear());
    let devices = Devices::new(&net).await.expect("devices");
    let engine = start(dir.path(), &devices);
    let mut first = devices.pair().await.expect("initial window");
    first.until(|w| w.listed && w.here() && w.agents).await.expect("initial list");
    drop(first);
    sleep(Duration::from_secs(3)).await;
    let before = net.count().bytes;
    let mut window = devices.open(Saved::new(), 3).expect("another window");
    window.until(|w| w.listed && w.here() && w.agents).await.expect("another list");
    sleep(Duration::from_secs(3)).await;
    let sent = net.count().bytes - before;
    assert!(!net.count().readable);
    kill(engine).await;
    assert!(sent > 0 && sent < 16_700, "{sent} bytes for a short list");
}

/// The numbered day opens immediately after pairing. Also measure a full restart with the same keys.
#[tokio::test(start_paused = true)]
async fn a_live_device_and_a_restarted_device_both_get_the_list() {
    let net = Net::new(85, clear());
    let mut devices = Devices::new(&net).await.expect("devices");
    let dir = tempfile::tempdir().expect("private folder");
    let engine = start(dir.path(), &devices);
    let mut first = devices.pair().await.expect("pair");
    first.until(|w| w.listed && w.here() && w.agents).await.expect("first list");
    drop(first);
    let mut readings = Vec::new();
    for restart in [false, true] {
        if restart {
            devices.reboot(&net).await.expect("restart")
        }
        sleep(Duration::from_secs(3)).await;
        let before = net.count().bytes;
        let begin = Instant::now();
        let mut reader = devices.open(Saved::new(), 3).expect("paired device");
        reader.until(|w| w.listed && w.here() && w.agents).await.expect("list");
        let elapsed = begin.elapsed();
        sleep(Duration::from_secs(3)).await;
        let bytes = net.count().bytes - before;
        eprintln!("first list after restart {restart}, {} ms, {bytes} bytes", elapsed.as_millis());
        assert!(!net.count().readable);
        readings.push((elapsed, bytes));
    }
    kill(engine).await;
    let (warm, cold) = (readings[0], readings[1]);
    assert!(warm.0 < cold.0 && warm.1 < cold.1, "a warm path still paid for a handshake");
    // Ordinary jitter made two cold starts look different even when the spare expired after 1 ms.
    assert!(warm.1 * 2 < cold.1, "a second handshake still crossed the wire");
}
