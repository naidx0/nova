//! What a session leaves running, with real servers in real programs: seen, stopped, started again, and nobody else's.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_host::{LOOKED, Limits, Options};
use nova_model::{tools::What, *};
use std::{
    net::TcpStream,
    path::PathBuf,
    sync::atomic::Ordering::SeqCst,
    time::{Duration, Instant},
};

const NOVA: &str = env!("CARGO_BIN_EXE_nova-host");

struct Place {
    #[cfg_attr(windows, expect(dead_code, reason = "only held here, so that it lives"))]
    host: Engine,
    w: Window,
    space: WorkspaceId,
    /// Goes last: what still runs writes into it.
    folder: tempfile::TempDir,
}

/// A small server with a page, on a port of its own. Its shell stays over it, so it is a child of what was started.
struct Site(PathBuf);

/// Also when a test fails nothing of it stays. On Windows it ends with the engine.
impl Drop for Site {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Ok(id) = std::fs::read_to_string(self.0.join("runs")) {
            // The number can be somebody else's by now.
            let said =
                std::process::Command::new("/bin/ps").args(["-o", "command=", "-p", &id]).output().unwrap().stdout;
            if String::from_utf8_lossy(&said).contains(&*self.0.to_string_lossy()) {
                let _ = std::process::Command::new("/bin/kill").args(["-9", &id]).status();
            }
        }
    }
}

impl Site {
    fn command(&self) -> String {
        let run = format!("{NOVA} pretend-server {} http", self.0.display());
        if cfg!(windows) { format!("{run} & rem") } else { format!("{run}; true") }
    }

    fn port(&self) -> u16 {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(port) = std::fs::read_to_string(self.0.join("port")).ok().and_then(|it| it.parse().ok()) {
                return port;
            }
            assert!(Instant::now() < end, "it never listened");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn open(&self) -> bool {
        TcpStream::connect(("127.0.0.1", self.port())).is_ok()
    }

    fn starts(&self) -> usize {
        std::fs::read_to_string(self.0.join("log"))
            .unwrap_or_default()
            .lines()
            .filter(|it| it.starts_with("start"))
            .count()
    }
}

impl Place {
    async fn new() -> Self {
        Self::at(tempfile::tempdir().unwrap()).await
    }

    async fn at(folder: tempfile::TempDir) -> Self {
        Self::by(folder, Engine::start).await
    }

    async fn by(folder: tempfile::TempDir, starts: fn(&std::path::Path) -> Engine) -> Self {
        let host = starts(folder.path());
        let mut w = Window::open(folder.path());
        let (space, shop) = (WorkspaceId::new(), folder.path().join("shop"));
        std::fs::create_dir(&shop).unwrap();
        w.ok(Act::MakeWorkspace { id: space, name: "shop".into(), folder: Some(shop.display().to_string()) }).await;
        Self { folder, host, w, space }
    }

    fn site(&self, name: &str) -> Site {
        let at = nova_model::files::real(self.folder.path()).unwrap().join(name);
        std::fs::create_dir(&at).unwrap();
        std::fs::write(at.join("behave"), "same-port").unwrap();
        std::fs::write(at.join("page.html"), format!("<html><title>The {name}</title></html>")).unwrap();
        Site(at)
    }

    async fn session(&mut self, name: &str) -> ThingId {
        let (id, kind) = (ThingId::new(), Kind::Thread { pick: Some(pick("fine")) });
        self.w.ok(Act::Make { id, workspace: self.space, kind, name: Some(name.into()) }).await;
        self.w.look_at(id).await;
        id
    }

    /// Its agent leaves this server behind, and its turn ends.
    async fn leaves(&mut self, thing: ThingId, site: &Site) {
        let ends = self.w.ends(thing).len();
        self.w.say(thing, &format!("serve {}\nsay It runs", site.command())).await;
        self.w.until("the end", |w| w.ends(thing).len() > ends).await;
        let port = site.port();
        self.w.until("the server in the list", |w| on(w, thing) == [port]).await;
    }

    /// They say something there, and it is answered.
    #[cfg(unix)]
    async fn comes(&mut self, thing: ThingId) {
        let ends = self.w.ends(thing).len();
        self.w.say(thing, "say Still here").await;
        self.w.until("it answered", |w| w.ends(thing).len() > ends && !w.busy(thing)).await;
    }

    async fn settle(&mut self, id: ThingId, settled: bool) {
        self.w.ok(Act::Settle { id, settled, at: None }).await;
    }
}

/// The ports that run for a session.
fn on(w: &Window, thing: ThingId) -> Vec<u16> {
    w.jobs
        .iter()
        .filter(|it| it.thing == thing && it.state == JobState::Runs)
        .flat_map(|it| it.ports.iter().map(|it| it.port))
        .collect()
}

fn stopped_lines(w: &Window, thing: ThingId) -> Vec<String> {
    let line = |it: &Item| {
        if let Body::Did(did) = &it.body {
            (did.what == What::Stopped).then(|| format!("{} {}", did.verb(), did.name))
        } else {
            None
        }
    };
    w.all(thing).filter_map(line).collect()
}

#[tokio::test]
async fn a_session_that_i_put_away_stops_its_server_and_undo_starts_it_again() {
    let mut p = Place::new().await;
    let (till, blog) = (p.site("till"), p.site("blog"));
    let (one, other) = (p.session("Till").await, p.session("Blog").await);
    p.leaves(one, &till).await;
    p.leaves(other, &blog).await;
    p.w.until("its title", |w| {
        w.jobs.iter().any(|it| it.thing == one && it.ports[0].page.as_deref() == Some("The till"))
    })
    .await;
    let job = p.w.jobs.iter().find(|it| it.thing == one).unwrap().clone();
    assert_eq!((job.kind, job.state), (JobKind::Server, JobState::Runs));
    assert!(job.words.contains("pretend-server") && job.folder.ends_with("shop") && job.call.is_some(), "{job:?}");

    let began = Instant::now();
    p.settle(one, true).await;
    while till.open() {
        assert!(began.elapsed() < Duration::from_secs(2), "still there");
        p.w.wait(20).await;
    }
    p.w.until("that it is stopped", |w| {
        w.jobs.iter().any(|it| it.id == job.id && it.state == JobState::Stopped && it.settled)
    })
    .await;
    p.w.until("the line", |w| stopped_lines(w, one) == [format!("Stopped 1 server: {}", till.port())]).await;
    assert_eq!(stopped(std::slice::from_ref(&job)), Some(format!("Stopped 1 server: {}", till.port())));
    #[cfg(unix)]
    {
        let all = std::process::Command::new("/bin/ps").args(["-Awwo", "args="]).output().unwrap();
        assert!(
            !String::from_utf8_lossy(&all.stdout).contains(&till.0.display().to_string()),
            "something of it is left"
        );
    }
    assert!(blog.open() && on(&p.w, other) == [blog.port()], "that of the session beside it");
    assert!(stopped_lines(&p.w, other).is_empty());

    p.settle(one, false).await;
    p.w.until("it runs again", |w| on(w, one) == [till.port()]).await;
    assert!(till.open());
    let again = p.w.jobs.iter().find(|it| it.thing == one).unwrap().clone();
    assert_eq!((again.id, &again.folder, till.starts()), (job.id, &job.folder, 2));
    // It belongs to the session, so it goes with it once more, and only once there.
    assert_eq!(p.w.thing(again.terminal.unwrap()).with, Some(one));
    p.settle(one, true).await;
    p.w.until("stopped again", |w| on(w, one).is_empty() && !till.open()).await;
    assert!(blog.open());
}

/// What the person started in a terminal that the agent had opened carries the word of the session. Nova cannot know whose it
/// is, so it is named and has its Stop. Nobody pressed that: to put the session away is no Stop of it.
#[tokio::test]
#[cfg(windows)]
async fn what_only_carries_the_word_of_a_session_goes_on_when_i_put_that_away() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    let starts = "(Start-Process ping -ArgumentList '-n 120 127.0.0.1' -WindowStyle Hidden -PassThru).Id";
    let mut it = std::process::Command::new("powershell");
    it.args(["-NoProfile", "-Command", starts]).env(nova_agents::runs::SESSION, one.0.to_string());
    let said = it.output().unwrap();
    let id: u32 = String::from_utf8_lossy(&said.stdout).trim().parse().unwrap();
    let born = nova_agents::runs::born(id).unwrap();
    p.w.until("its name in the list", |w| {
        w.jobs
            .iter()
            .any(|it| it.thing == one && it.state == JobState::Runs && it.words.to_lowercase().contains("ping"))
    })
    .await;
    p.settle(one, true).await;
    p.w.until("the server of the agent stops", |_| !till.open()).await;
    p.w.wait(3_000).await;
    let lives = nova_agents::runs::born(id) == Some(born);
    _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
    assert!(lives, "it ended with the session, and nobody had pressed its Stop");
}

#[tokio::test]
async fn nothing_stops_before_its_agent_and_its_helpers_are_done() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    // Its own turn.
    let ends = p.w.ends(one).len();
    p.w.say(one, "sleep 2500\nsay done").await;
    p.w.until("its turn", |w| w.busy(one)).await;
    p.settle(one, true).await;
    p.w.wait(1_500).await;
    assert!(till.open() && p.w.ends(one).len() == ends, "in the middle of the work");
    p.w.until("the end", |w| w.ends(one).len() > ends).await;
    p.w.until("then it stops", |_| !till.open()).await;
    p.settle(one, false).await;
    p.w.until("again", |w| on(w, one) == [till.port()]).await;
    // A helper's.
    p.w.say(one, "tool start {\"name\": \"Hand\", \"words\": \"hold\"}").await;
    p.w.until("a helper", |w| w.things.values().any(|it| it.name == "Hand" && matches!(it.mark, Mark::Working { .. })))
        .await;
    p.w.until("its turn is over", |w| w.ends(one).len() > ends + 1).await;
    p.settle(one, true).await;
    p.w.wait(1_500).await;
    assert!(till.open(), "its helper is at work");
    std::fs::write(p.folder.path().join("go"), "").unwrap();
    p.w.until("then it stops", |_| !till.open()).await;
    assert!(p.w.thing(one).settled, "what its helper brought did not bring it back");
}

/// The order of the settled is that of the presses. The press says when it was, and what a helper brings later moves nothing.
#[tokio::test]
async fn a_settled_session_keeps_the_time_of_the_press_when_its_helper_ends() {
    let mut p = Place::new().await;
    let one = p.session("Till").await;
    p.w.say(one, "tool start {\"name\": \"Hand\", \"words\": \"hold\"}").await;
    p.w.until("a helper", |w| w.things.values().any(|it| it.name == "Hand" && matches!(it.mark, Mark::Working { .. })))
        .await;
    p.w.until("its turn is over", |w| w.ends(one).len() == 1).await;
    // By the clock of a window that is minutes behind. As it comes over the wire.
    let at = p.w.thing(one).made - 300_000;
    let press = |at| serde_json::json!({"settle": {"id": one, "settled": true, "at": at}});
    p.w.ok(serde_json::from_value(press(at)).unwrap()).await;
    assert_eq!(p.w.thing(one).settled_at, Some(at));
    p.w.ok(serde_json::from_value(press(at + 1)).unwrap()).await;
    assert_eq!(p.w.thing(one).settled_at, Some(at), "it was settled already");
    std::fs::write(p.folder.path().join("go"), "").unwrap();
    p.w.until("it heard what its helper brought", |w| w.ends(one).len() == 2 && !w.busy(one)).await;
    assert!(p.w.thing(one).settled);
    assert_eq!(p.w.thing(one).settled_at, Some(at));
}

/// Computers differ by minutes, and by hours where somebody set the clock by hand. More than a day ahead is no time.
#[tokio::test]
async fn a_press_from_a_clock_that_is_far_ahead_gets_the_time_of_the_engine() {
    let mut p = Place::new().await;
    let one = p.session("Till").await;
    p.w.say(one, "say Fine.").await;
    p.w.until("its turn is over", |w| w.ends(one).len() == 1 && !w.busy(one)).await;
    let hour = 3_600_000;
    let now = p.w.thing(one).touched;
    let press = |settled, at: i64| serde_json::json!({"settle": {"id": one, "settled": settled, "at": at}});
    p.w.ok(serde_json::from_value(press(true, now + 5 * hour)).unwrap()).await;
    assert_eq!(p.w.thing(one).settled_at, Some(now + 5 * hour), "hours are taken as they are");
    p.w.ok(serde_json::from_value(press(false, now)).unwrap()).await;
    p.w.ok(serde_json::from_value(press(true, now + 365 * 24 * hour)).unwrap()).await;
    let at = p.w.thing(one).settled_at.unwrap();
    assert!((now..now + hour).contains(&at), "{} days ahead", (at - now) / (24 * hour));
}

#[tokio::test]
async fn a_server_in_a_terminal_of_the_session_goes_with_it_and_any_other_terminal_stays() {
    let mut p = Place::new().await;
    let (till, mine) = (p.site("till"), p.site("mine"));
    let one = p.session("Till").await;
    let shell = |site: &Site| {
        if cfg!(windows) {
            format!("cmd /d /c {}", site.command())
        } else {
            format!("/bin/sh -c \"{}\"", site.command())
        }
    };
    let mut made = vec![];
    for (site, with) in [(&till, Some(one)), (&mine, None)] {
        let id = ThingId::new();
        p.w.ok(Act::Make { id, workspace: p.space, kind: Kind::Terminal { shell: Some(shell(site)) }, name: None })
            .await;
        p.w.ok(Act::With { id, to: with }).await;
        let size = terminal::Size { cols: 80, rows: 24 };
        p.w.send(Up::Terminal { thing: id, up: terminal::TerminalUp::Open { size, front: true, pen: None } });
        p.w.until("it listens", |_| site.0.join("port").exists()).await;
        made.push(id);
    }
    p.w.until("only that of the session", |w| on(w, one) == [till.port()] && w.jobs.len() == 1).await;
    let job = p.w.jobs[0].clone();
    assert_eq!(job.terminal, Some(made[0]));
    let there = running_until(&mut p.w, |all| all.iter().any(|it| it.port.is_some())).await;
    // Another test beside this one may show its pages, and those are found wherever they run.
    let ours = [till.port(), mine.port()];
    let own: Vec<_> = there.iter().map(|it| (it.terminal, it.port.as_ref().map(|it| it.port))).collect();
    let own: Vec<_> =
        own.into_iter().filter(|it| it.0.is_some() || it.1.is_some_and(|port| ours.contains(&port))).collect();
    assert_eq!(own, [(Some(made[1]), Some(mine.port()))], "that of the session is among its jobs");
    let stops = |thing: ThingId| Act::Job { thing, job: JobId(thing.0), on: false, since: None };
    assert_eq!(p.w.no(stops(ThingId::new())).await, NoCode::Late, "no such terminal");
    // I stop it by itself, and start it again in the same terminal.
    p.w.ok(Act::Job { thing: one, job: job.id, on: false, since: None }).await;
    p.w.until("stopped", |w| w.jobs.iter().any(|it| it.state == JobState::Stopped && !it.settled) && !till.open())
        .await;
    p.w.ok(Act::Job { thing: one, job: job.id, on: true, since: None }).await;
    p.w.until("runs", |w| on(w, one) == [till.port()]).await;
    assert_eq!((p.w.jobs[0].id, p.w.jobs[0].terminal), (job.id, Some(made[0])));
    p.settle(one, true).await;
    p.w.until("stopped with it", |w| on(w, one).is_empty() && !till.open()).await;
    assert!(mine.open(), "nobody gave that one to a session");
    // What runs in a terminal has the number of that terminal, and a press ends it.
    p.w.ok(stops(made[1])).await;
    p.w.until("it is gone", |_| !mine.open()).await;
    // One that nobody knows.
    assert_eq!(p.w.no(Act::Job { thing: one, job: JobId::new(), on: false, since: None }).await, NoCode::Late);
}

/// The press waited for the line, and meanwhile somebody stopped that server and started it again at another window.
#[tokio::test]
async fn a_stop_for_a_server_leaves_the_one_that_began_since() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    p.w.until("it runs", |w| on(w, one) == [till.port()] && w.jobs.len() == 1).await;
    let job = p.w.jobs[0].clone();
    let stop = |job: &Job| Act::Job { thing: one, job: job.id, on: false, since: Some(job.since) };
    // The clock of a computer can be put right by a moment, and it is the same server for that.
    p.w.wait(2_500).await;
    p.w.ok(stop(&Job { since: job.since - 900, ..job.clone() })).await;
    p.w.until("stopped", |w| w.jobs.iter().any(|it| it.state == JobState::Stopped) && !till.open()).await;
    p.w.ok(Act::Job { thing: one, job: job.id, on: true, since: None }).await;
    p.w.until("runs again", |w| on(w, one) == [till.port()]).await;
    let Outcome::No(no) = p.w.act(stop(&job)).await else { panic!("it stopped the new one") };
    assert_eq!((no.code, &*no.words), (NoCode::Late, "This was started again since then, so it goes on."));
    p.w.wait(500).await;
    assert!(till.open());
    let now = p.w.jobs[0].clone();
    p.w.ok(stop(&now)).await;
    p.w.until("that one stops", |w| w.jobs.iter().any(|it| it.state == JobState::Stopped) && !till.open()).await;
}

/// What a person started themselves, in no terminal of Nova. It goes with this.
struct Theirs(Site, std::process::Child);

impl Drop for Theirs {
    fn drop(&mut self) {
        let _ = self.1.kill();
        let _ = self.1.wait();
    }
}

impl Theirs {
    fn starts(site: Site, program: &std::path::Path) -> Self {
        let mut it = std::process::Command::new(program);
        it.arg("pretend-server").arg(&site.0).arg("http").current_dir(&site.0);
        let child = it.spawn().unwrap();
        site.port();
        Self(site, child)
    }

    /// The same program by another name.
    fn named(site: Site, name: &str) -> Self {
        let program = site.0.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        std::fs::copy(NOVA, &program).unwrap();
        Self::starts(site, &program)
    }
}

const HOUR: u64 = 3_600_000;

impl Place {
    /// So many megabytes the program of this server has now, and so many milliseconds it worked until now.
    fn weighs(&self, all: &[(&Site, u64, u64)]) {
        let id = |it: &Site| std::fs::read_to_string(it.0.join("runs")).unwrap();
        let line = |(site, mega, worked): &(&Site, u64, u64)| format!("{} {mega} {worked}\n", id(site).trim());
        let next = self.folder.path().join("weighs.new");
        std::fs::write(&next, all.iter().map(line).collect::<String>()).unwrap();
        std::fs::rename(next, self.folder.path().join("weighs")).unwrap();
    }

    /// The clock of the engine goes ahead by so much from the start on.
    async fn ahead(&mut self, ms: u64) {
        std::fs::write(self.folder.path().join("clock"), ms.to_string()).unwrap();
        self.w.wait(100).await;
    }

    async fn held(&mut self) -> Vec<Weight> {
        self.w.got.clear();
        self.w.send(Up::Get { id: 11, get: Get::Holds });
        self.w.until("what they hold", |w| !w.got.is_empty()).await;
        let Got::Holds(all) = &self.w.got[0] else { panic!("{:?}", self.w.got) };
        all.clone()
    }

    fn job(&self, thing: ThingId) -> Job {
        self.w.jobs.iter().find(|it| it.thing == thing).unwrap().clone()
    }

    fn idle(&self, thing: ThingId) -> Option<u32> {
        self.w.jobs.iter().find(|it| it.thing == thing)?.idle
    }
}

/// Whoever looks reads how much each holds, and it is the number of that moment.
#[tokio::test]
async fn how_much_a_server_holds_is_said_to_who_asks() {
    let mut p = Place::new().await;
    let (till, blog) = (p.site("till"), p.site("blog"));
    let (one, other) = (p.session("Till").await, p.session("Blog").await);
    p.leaves(one, &till).await;
    p.leaves(other, &blog).await;
    p.weighs(&[(&till, 1_800, 0), (&blog, 40, 0)]);
    // An answer may be from a second ago.
    p.w.wait(1_100).await;
    let (a, b) = (p.job(one), p.job(other));
    let of = |all: &[Weight], id: JobId| all.iter().find(|it| it.job == id).map(|it| it.mega);
    let all = p.held().await;
    assert_eq!((all.len(), of(&all, a.id), of(&all, b.id)), (2, Some(1_800), Some(40)));
    let asked = all.iter().find(|it| it.job == a.id).unwrap().asked;
    assert!((a.since..=a.since + 60_000).contains(&asked), "nobody knows more than that it is new: {asked}");
    let mine = Theirs::starts(p.site("shop/garden"), std::path::Path::new(NOVA));
    p.weighs(&[(&till, 1_900, 0), (&mine.0, 700, 0)]);
    p.w.wait(2_100).await;
    let all = p.held().await;
    assert_eq!((of(&all, a.id), of(&all, b.id)), (Some(1_900), Some(0)));
    let port = mine.0.port();
    let of_mine = |all: &[Running]| all.iter().find(|it| it.port.as_ref().is_some_and(|it| it.port == port)).cloned();
    let there = running_until(&mut p.w, |all| of_mine(all).is_some()).await;
    assert_eq!(of_mine(&there).unwrap().mega, 700, "also of what nobody began in Nova");
}

/// The owner's day: a server of 1.8 GB ran for four hours, and nobody saw it. Its session says so once, and what the person
/// said of it holds, also when the engine is another by then.
#[tokio::test]
async fn a_large_server_that_nobody_asks_for_hours_is_named_once() {
    let mut p = Place::new().await;
    let (till, blog) = (p.site("till"), p.site("blog"));
    let (one, other) = (p.session("Till").await, p.session("Blog").await);
    p.leaves(one, &till).await;
    p.leaves(other, &blog).await;
    p.weighs(&[(&till, 1_800, 0), (&blog, 900, 0)]);
    p.w.until("its title", |w| w.jobs.iter().all(|it| it.ports[0].page.is_some())).await;
    p.ahead(HOUR + HOUR / 2).await;
    p.w.wait(3_000).await;
    assert_eq!(p.idle(one), None, "it runs for an hour and a half");
    p.ahead(4 * HOUR).await;
    p.w.until("that it is named", |w| w.jobs.iter().any(|it| it.thing == one && it.idle == Some(1_800))).await;
    assert_eq!(p.idle(other), None, "that one is small");
    let job = p.job(one);
    p.w.ok(Act::KeepJob { thing: one, job: job.id }).await;
    p.w.until("that it is not named", |w| w.jobs.iter().all(|it| it.idle.is_none())).await;
    p.ahead(9 * HOUR).await;
    p.w.wait(3_000).await;
    assert_eq!(p.idle(one), None, "it was said once");
    assert!(till.open() && blog.open(), "and nothing stopped by itself");
    assert_eq!(p.w.no(Act::KeepJob { thing: one, job: JobId::new() }).await, NoCode::Late);
    #[cfg(unix)]
    {
        // What it left outlives it.
        p.host.kill_and_start();
        p.w = Window::open(p.folder.path());
        p.w.until("both again", |w| on(w, one).len() + on(w, other).len() == 2).await;
        p.ahead(12 * HOUR).await;
        p.w.wait(3_000).await;
        assert_eq!(p.idle(one), None, "the person said it to the engine before");
    }
}

/// Somebody who has a page of it open needs it, and so does one whose program works.
#[tokio::test]
async fn a_server_that_somebody_uses_is_not_named() {
    let mut p = Place::new().await;
    let (till, blog, shop) = (p.site("till"), p.site("blog"), p.site("kiosk"));
    let (one, other, third) = (p.session("Till").await, p.session("Blog").await, p.session("Kiosk").await);
    for (thing, site) in [(one, &till), (other, &blog), (third, &shop)] {
        p.leaves(thing, site).await;
    }
    let line = TcpStream::connect(("127.0.0.1", till.port())).unwrap();
    p.weighs(&[(&till, 2_000, 0), (&blog, 2_000, 0), (&shop, 2_000, 0)]);
    p.w.wait(3_000).await;
    // Ten minutes of work in three hours.
    p.weighs(&[(&till, 2_000, 0), (&blog, 2_000, 600_000), (&shop, 2_000, 0)]);
    p.ahead(3 * HOUR).await;
    p.w.until("that nobody uses", |w| w.jobs.iter().any(|it| it.thing == third && it.idle.is_some())).await;
    assert_eq!((p.idle(one), p.idle(other)), (None, None));
    // One that was named and is asked for something is named no more, and not a second time.
    let again = TcpStream::connect(("127.0.0.1", shop.port())).unwrap();
    p.ahead(3 * HOUR + HOUR / 4).await;
    p.w.until("it is used", |w| w.jobs.iter().all(|it| it.idle.is_none())).await;
    drop((line, again));
    p.ahead(9 * HOUR).await;
    p.w.until("the others now", |w| w.jobs.iter().filter(|it| it.idle.is_some()).count() == 2).await;
    assert_eq!(p.idle(third), None);
}

async fn running(w: &mut Window) -> Vec<Running> {
    w.got.clear();
    w.send(Up::Get { id: 9, get: Get::Running });
    w.until("what runs", |w| !w.got.is_empty()).await;
    let Got::Running(all) = &w.got[0] else { panic!("{:?}", w.got) };
    all.clone()
}

/// The same until it is so: what was looked at a moment ago is not looked at again.
async fn running_until(w: &mut Window, so: impl Fn(&[Running]) -> bool) -> Vec<Running> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let all = running(w).await;
        if so(&all) {
            return all;
        }
        assert!(Instant::now() < end, "{all:?}");
        w.wait(200).await;
    }
}

/// However often it is asked, there is one look for all who ask. The engine runs in this test, where its looks are counted.
#[tokio::test]
async fn who_asks_what_runs_looks_at_no_programs_themselves() {
    let folder = tempfile::tempdir().unwrap();
    let options = Options {
        folder: folder.path().into(),
        name: "Here".into(),
        agents: vec![],
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    drop(tokio::spawn(nova_host::run(options)));
    let end = Instant::now() + Duration::from_secs(20);
    while !folder.path().join("host.lock").exists() {
        assert!(Instant::now() < end, "the engine never came");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut w = Window::open(folder.path());
    running(&mut w).await;
    let (was, began) = (LOOKED.load(SeqCst), Instant::now());
    for _ in 0..50 {
        running(&mut w).await;
    }
    // By itself it looks every two seconds, and what is as old is not new to whoever asks.
    let most = 2 + began.elapsed().as_secs() as usize;
    let looks = LOOKED.load(SeqCst) - was;
    assert!(looks <= most, "{looks} looks at all programs for fifty questions, and {most} are enough");
}

/// The person's own servers stand on a new tab, whoever started them. Of all else that listens on a computer nothing does.
#[tokio::test]
async fn a_server_that_i_started_myself_is_found_when_it_is_of_a_project_or_only_shows_pages() {
    let mut p = Place::new().await;
    assert_eq!(running(&mut p.w).await, [], "nothing runs in this project");
    let garden = Theirs::starts(p.site("shop/garden"), std::path::Path::new(NOVA));
    let store = Theirs::named(p.site("shop/store"), "postgres");
    let far = Theirs::starts(p.site("far"), std::path::Path::new(NOVA));
    let notes = Theirs::named(p.site("notes"), "hugo");
    let ports = [garden.0.port(), notes.0.port()];
    let on = |all: &[Running], port: u16| all.iter().any(|it| it.port.as_ref().is_some_and(|it| it.port == port));
    let all = running_until(&mut p.w, |all| ports.iter().all(|it| on(all, *it))).await;
    let its = |of: &Theirs| all.iter().find(|it| it.port.as_ref().is_some_and(|it| it.port == of.0.port()));
    let title = |it: Option<&Running>| it.and_then(|it| it.port.as_ref()?.page.clone());
    assert_eq!(title(its(&garden)).as_deref(), Some("The shop/garden"), "{all:?}");
    assert_eq!(title(its(&notes)).as_deref(), Some("The notes"), "{all:?}");
    assert!(its(&garden).unwrap().terminal.is_none() && its(&garden).unwrap().since > 0);
    assert_eq!((its(&store), its(&far)), (None, None), "a store of data, and a program of no project");
    let told = serde_json::to_string(&all).unwrap();
    assert!(!told.contains("pretend-server"), "nothing of the line it was started with: {told}");
    // Nobody asks it for its title again.
    std::fs::write(garden.0.0.join("page.html"), "<title>Another</title>").unwrap();
    let port = garden.0.port();
    let again = running(&mut p.w).await;
    let it = again.iter().filter_map(|it| it.port.as_ref()).find(|it| it.port == port);
    assert_eq!(it.and_then(|it| it.page.as_deref()), Some("The shop/garden"));
    drop(garden);
    running_until(&mut p.w, |all| !on(all, port)).await;
}

/// A project can be reached over a link, as everything in the temporary folder of a Mac is. A program says where it really is.
#[cfg(unix)]
#[tokio::test]
async fn a_server_is_of_a_project_also_when_its_folder_is_reached_over_a_link() {
    let mut p = Place::new().await;
    let garden = Theirs::starts(p.site("garden"), std::path::Path::new(NOVA));
    let link = p.folder.path().join("over-a-link");
    std::os::unix::fs::symlink(&garden.0.0, &link).unwrap();
    let folder = Some(link.display().to_string());
    p.w.ok(Act::MakeWorkspace { id: WorkspaceId::new(), name: "garden".into(), folder }).await;
    let its = |it: &Running| it.port.as_ref().is_some_and(|it| it.port == garden.0.port());
    running_until(&mut p.w, |all| all.iter().any(its)).await;
}

#[tokio::test]
async fn an_agent_that_puts_itself_away_says_what_will_stop() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    p.w.say(one, "tool settings {\"what\": \"settle\"}").await;
    p.w.until("its answer", |w| w.words(one).last().is_some_and(|it| it.contains("1 server"))).await;
    let said = p.w.words(one).last().unwrap().to_string();
    assert!(said.contains(&format!("1 server: {}", till.port())) && said.contains("when this turn ends"), "{said}");
}

/// The engine is killed: the server goes on, and the next engine knows whose it is.
#[cfg(unix)]
#[tokio::test]
async fn a_server_that_outlives_the_engine_is_still_the_sessions() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    let starts = p.w.starts.len();
    p.host.kill_and_start();
    p.w.jobs.clear();
    p.w.until("the engine again", |w| w.starts.len() > starts && on(w, one) == [till.port()]).await;
    assert_eq!(till.starts(), 1);
    // Whoever deletes the session does not leave it behind, either.
    p.w.ok(Act::Delete { id: one }).await;
    p.w.until("it is gone", |w| w.jobs.is_empty() && !till.open()).await;
}

/// The engine dies while a server takes its time to end. Undo starts it again all the same.
#[cfg(unix)]
#[tokio::test]
async fn a_server_that_ends_while_the_engine_dies_is_not_forgotten() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    let slow = format!("trap : TERM; {} pretend-server {} http; sleep 0.5", NOVA, till.0.display());
    p.w.say(one, &format!("serve {slow}\nsay It runs")).await;
    p.w.until("the server in the list", |w| on(w, one).len() == 1).await;
    p.settle(one, true).await;
    p.w.until("the server is gone and its shell is not", |_| !till.open()).await;
    p.host.kill();
    // Nothing of it is left when the next engine looks.
    p.w.wait(900).await;
    let starts = p.w.starts.len();
    p.w.jobs.clear();
    p.host.start_again();
    p.w.until("the engine again", |w| w.starts.len() > starts).await;
    p.settle(one, false).await;
    p.w.until("it runs again", |w| on(w, one) == [till.port()]).await;
    assert_eq!(till.starts(), 2);
}

/// The disk is full, or nearly, when a session with a server is put away. Either nothing happens, or the server stops and
/// undo starts it again.
#[cfg(unix)]
#[tokio::test]
#[ignore = "needs a small disk of its own"]
async fn a_server_that_stops_on_a_full_disk_comes_back_with_undo() {
    let mut p = Place::at(crate::disk::small()).await;
    let (till, pad) = (p.site("till"), p.folder.path().join("padding"));
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    let (mut starts, mut full) = (1, 0);
    // So much is left, in KB. Without a number it gets full right after they pressed.
    for left in [Some(0), Some(8), Some(16), Some(32), Some(64), None, None] {
        if let Some(left) = left {
            crate::disk::fill(&pad);
            let all = std::fs::metadata(&pad).unwrap().len();
            std::fs::File::options().write(true).open(&pad).unwrap().set_len(all - (left << 10)).unwrap();
        }
        let put = p.w.act(Act::Settle { id: one, settled: true, at: None }).await;
        if left.is_none() {
            crate::disk::fill(&pad);
        }
        p.w.wait(2_000).await;
        full += usize::from(put != Outcome::Ok);
        assert_eq!(till.open(), put != Outcome::Ok, "{left:?}: {put:?}");
        std::fs::remove_file(&pad).unwrap();
        if put == Outcome::Ok {
            p.settle(one, false).await;
            starts += 1;
        }
        p.w.until("it runs", |w| on(w, one) == [till.port()]).await;
        assert_eq!(till.starts(), starts, "{left:?}");
    }
    assert!(full > 0 && starts > 1, "{full} refused, {starts} starts");
}

/// On a busy computer a server is told to end and is still there when the patience for it is over. It ends a moment later.
#[tokio::test]
async fn a_server_that_ends_late_was_stopped_all_the_same() {
    let mut p = Place::new().await;
    let holds = p.folder.path().join("slow-end");
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    // They come back while it is on its way out.
    std::fs::write(&holds, "").unwrap();
    p.settle(one, true).await;
    p.w.until("that it stops", |w| w.jobs.iter().any(|it| it.state == JobState::Stopping)).await;
    p.w.say(one, "say Still here").await;
    p.w.until("an answer", |w| w.words(one).contains(&"Still here") && !w.busy(one)).await;
    std::fs::remove_file(&holds).unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while till.starts() < 2 || !till.open() {
        assert!(Instant::now() < end, "they are back, and it is gone: {:?}", p.w.jobs);
        p.w.wait(20).await;
    }
    p.w.until("the server in the list", |w| on(w, one) == [till.port()]).await;
    // They stay away, and undo brings it back much later.
    assert!(stopped_lines(&p.w, one).is_empty(), "for them it never stopped");
    std::fs::write(&holds, "").unwrap();
    p.settle(one, true).await;
    p.w.until("that it stops", |w| w.jobs.iter().any(|it| it.state == JobState::Stopping)).await;
    p.w.wait(400).await;
    assert!(stopped_lines(&p.w, one).is_empty(), "it is still there");
    std::fs::remove_file(&holds).unwrap();
    p.w.until("that it is stopped", |w| {
        w.jobs.iter().any(|it| it.state == JobState::Stopped && it.settled) && !till.open()
    })
    .await;
    p.w.until("the line", |w| stopped_lines(w, one) == [format!("Stopped 1 server: {}", till.port())]).await;
    p.settle(one, false).await;
    p.w.until("it runs again", |w| on(w, one) == [till.port()]).await;
    // The press on Stop alone, too.
    let job = p.w.jobs.iter().find(|it| it.thing == one).unwrap().id;
    std::fs::write(&holds, "").unwrap();
    p.w.ok(Act::Job { thing: one, job, on: false, since: None }).await;
    p.w.until("that it stops", |w| w.jobs.iter().any(|it| it.state == JobState::Stopping)).await;
    std::fs::remove_file(&holds).unwrap();
    p.w.until("that it is stopped", |w| {
        w.jobs.iter().any(|it| it.id == job && it.state == JobState::Stopped && !it.settled) && !till.open()
    })
    .await;
    assert_eq!(till.starts(), 3);
}

/// Between putting away and stopping lies a look at everything that runs. Who comes back meanwhile keeps the server.
#[tokio::test]
async fn who_comes_back_before_it_stopped_keeps_the_server() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.leaves(one, &till).await;
    let (mut kept, mut again) = (0, 0);
    let [holds, looks] = ["slow-look", "looks"].map(|it| p.folder.path().join(it));
    for n in 0..31 {
        let (lines, starts) = (stopped_lines(&p.w, one).len(), till.starts());
        if n == 30 {
            // Which of the two is quicker in the rounds before is not for this test to say. Here it is still looking.
            std::fs::write(&holds, "").unwrap();
            p.settle(one, true).await;
            p.w.until("that it looks", |_| looks.exists()).await;
        } else if n % 3 == 0 {
            // In one breath: a look at everything can be quicker than an answer to the window.
            p.w.send(Up::Do(Do { id: ActId::new(), act: Act::Settle { id: one, settled: true, at: None } }));
        } else {
            p.settle(one, true).await;
            p.w.wait(n % 10).await;
        }
        p.w.say(one, "say Still here").await;
        p.w.until("it answered", |w| {
            w.words(one).iter().filter(|it| **it == "Still here").count() == n as usize + 1 && !w.busy(one)
        })
        .await;
        let held = holds.exists();
        if held {
            std::fs::remove_file(&holds).unwrap();
        }
        p.w.wait(100).await;
        if stopped_lines(&p.w, one).len() > lines {
            // It had stopped before they were back.
            assert!(!held, "they were back before it stopped");
            p.leaves(one, &till).await;
            continue;
        }
        let end = Instant::now() + Duration::from_secs(5);
        while !till.open() {
            assert!(Instant::now() < end, "round {n}: they are back, and it is gone");
            p.w.wait(20).await;
        }
        let port = till.port();
        p.w.until("the server in the list", |w| on(w, one) == [port]).await;
        assert!(!held || till.starts() == starts, "it never stopped, and started again");
        if till.starts() > starts { again += 1 } else { kept += 1 }
    }
    println!("went on {kept} times, started again {again} times");
    assert!(kept > 0, "it never just went on");
}

/// The first look comes right after the turn, when a server may not listen yet and is too young to be told.
#[cfg(unix)]
#[tokio::test]
async fn a_server_that_takes_a_second_to_listen_is_in_the_list() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    p.w.say(one, &format!("serve sleep 1; {}\nsay It runs", till.command())).await;
    p.w.until("the server in the list", |w| on(w, one).len() == 1).await;
    assert_eq!(on(&p.w, one), [till.port()]);
}

/// They come back while it stops, and leave again before it has started again. Then it runs when they are there, or the
/// talk says that it was stopped, and it never runs for a session that is away.
#[cfg(unix)]
#[tokio::test]
async fn who_leaves_again_before_it_started_again_never_loses_it_without_a_word() {
    async fn rounds(first: u64) {
        let mut p = Place::new().await;
        let till = p.site("till");
        let one = p.session("Till").await;
        p.w.say(one, &format!("serve trap : TERM; {}; sleep 0.3\nsay It runs", till.command())).await;
        p.w.until("the server in the list", |w| on(w, one).len() == 1).await;
        let port = till.port();
        for n in 0..4 {
            let (lines, back) = (stopped_lines(&p.w, one).len(), n % 2 == 0);
            p.settle(one, true).await;
            p.w.until("it stops", |w| on(w, one).is_empty()).await;
            p.comes(one).await;
            p.w.until("it is gone", |w| w.jobs.iter().all(|it| it.state != JobState::Stopping)).await;
            p.w.wait(first + n * 20).await;
            p.settle(one, true).await;
            if back {
                p.comes(one).await;
                p.w.wait(600).await;
                p.w.until("it runs, or it is said", |w| on(w, one) == [port] || stopped_lines(w, one).len() > lines)
                    .await;
            } else {
                p.w.until("it is said", |w| on(w, one).is_empty() && stopped_lines(w, one).len() > lines).await;
                p.w.wait(300).await;
                assert_eq!((till.open(), stopped_lines(&p.w, one).len()), (false, lines + 1), "{first} {n}");
            }
            p.settle(one, false).await;
            p.w.until("it runs again", |w| on(w, one) == [port]).await;
        }
    }
    tokio::join!(rounds(0), rounds(5), rounds(10), rounds(15));
}

#[tokio::test]
async fn a_late_exit_of_a_stopped_or_deleted_terminal_sends_nothing() {
    for delete in [false, true] {
        let mut p = Place::new().await;
        let site = p.site("test");
        let one = p.session("Test").await;
        let ask = serde_json::json!({"what": format!("$ {}", site.command()), "wake": true});
        p.w.say(one, &format!("tool open {ask}")).await;
        p.w.ended(one, 1).await;
        let port = site.port();
        p.w.until("the job", |w| on(w, one) == [port]).await;
        // The agent can have other jobs. Stop only the one in this terminal.
        let terminal =
            p.w.things.values().find(|it| it.from == Some(one) && matches!(it.kind, Kind::Terminal { .. })).unwrap().id;
        let job = p.w.jobs.iter().find(|job| job.terminal == Some(terminal)).unwrap().clone();
        if delete {
            p.w.ok(Act::Delete { id: terminal }).await;
            p.w.until("gone", |w| !w.things.contains_key(&terminal)).await;
        } else {
            p.w.ok(Act::Job { thing: one, job: job.id, on: false, since: None }).await;
            p.w.until("stopped", |w| w.thing(terminal).line == "Nova stopped it.").await;
        }
        let starts = p.w.starts.len();
        p.host.kill_and_start();
        p.w.until("restart", |w| w.starts.len() > starts).await;
        p.w.look_at(one).await;
        assert_eq!(p.w.all(one).filter(|it| matches!(it.body, Body::Said(_))).count(), 1);
        let ask = serde_json::json!({"what": "$ echo ready", "wake": true});
        p.w.say(one, &format!("tool open {ask}")).await;
        p.w.ended(one, 3).await;
        let exits = p.w.all(one).filter(|it| matches!(&it.body, Body::Said(s) if s.text.contains("exit code 0")));
        assert_eq!(exits.count(), 1);
    }
}

/// The session waits for what it opened there, so Stop in that session ends it.
#[tokio::test]
async fn stop_at_rest_ends_what_runs_in_a_terminal_for_it() {
    let mut p = Place::new().await;
    let one = p.session("Test").await;
    let command = if cfg!(windows) { "$ ping -n 60 127.0.0.1" } else { "$ sleep 60" };
    let ask = serde_json::json!({"what": command, "wake": true});
    p.w.say(one, &format!("tool open {ask}")).await;
    p.w.ended(one, 1).await;
    p.w.until("it waits", |w| w.thing(one).fares(0) == Fares::Waits).await;
    let terminal =
        p.w.things.values().find(|it| it.from == Some(one) && matches!(it.kind, Kind::Terminal { .. })).unwrap().id;
    p.w.ok(Act::Stop { thing: one }).await;
    p.w.until("stopped", |w| w.thing(terminal).line == "Nova stopped it.").await;
    assert_ne!(p.w.thing(one).fares(0), Fares::Waits);
    assert_eq!(p.w.all(one).filter(|it| matches!(it.body, Body::Said(_))).count(), 1, "nobody wakes it for that");
}

/// What runs is needed, however long nobody looked at it.
#[tokio::test]
async fn a_terminal_that_an_agent_opened_stays_while_its_server_runs_and_stops_when_the_agent_says_so() {
    let mut p = Place::new().await;
    let till = p.site("till");
    let one = p.session("Till").await;
    let tool = |name: &str, given: serde_json::Value| format!("tool {name} {given}");
    let does = async |p: &mut Place, script: String| {
        let ends = p.w.ends(one).len();
        p.w.say(one, &script).await;
        p.w.until("the end", |w| w.ends(one).len() > ends).await;
        p.w.words(one).last().unwrap().to_string()
    };
    does(&mut p, tool("open", serde_json::json!({"what": format!("$ {}", till.command())}))).await;
    let terminal = p.w.things.values().find(|it| matches!(it.kind, Kind::Terminal { .. })).unwrap().id;
    let port = till.port();
    p.w.until("the server in the list", |w| on(w, one) == [port]).await;
    let pages = (0..30).map(|n| tool("open", serde_json::json!({"what": format!("https://shop.example/{n}")})));
    does(&mut p, pages.collect::<Vec<_>>().join("\n")).await;
    assert!(p.w.things.values().any(|it| it.settled) && !p.w.thing(terminal).settled);
    let page = |it: &&Thing| matches!(it.kind, Kind::Page { .. });
    let pages: Vec<_> = p.w.things.values().filter(page).map(|it| tools::short(it.id.0)).collect();
    does(&mut p, tool("settings", serde_json::json!({"what": "settle", "to": "all"}))).await;
    let open: Vec<_> = p.w.things.values().filter(|it| it.from == Some(one) && !it.settled).map(|it| it.id).collect();
    assert_eq!(open, [terminal], "all but what runs");
    assert!(till.open());
    // The person has it now, and what runs there can be their own.
    p.w.send(Up::Keeps(vec![terminal]));
    let to = format!("{}, {}", tools::short(terminal.0), pages[0]);
    let said = does(&mut p, tool("settings", serde_json::json!({"what": "stop", "to": to}))).await;
    assert!(said.contains("The person has these") && said.contains(&tools::short(terminal.0)), "{said}");
    p.w.wait(500).await;
    assert!(till.open() && on(&p.w, one) == [port], "it goes on");
    p.w.send(Up::Keeps(vec![]));
    let said =
        does(&mut p, tool("settings", serde_json::json!({"what": "stop", "to": tools::short(terminal.0)}))).await;
    assert!(said.contains(&format!("1 server: {port}")), "{said}");
    p.w.until("it is stopped", |_| !till.open()).await;
}

/// Longer than an agent stays ready where nothing runs for it: see `idle` in `pretend::fill`.
const RESTS: u64 = 8_000;

/// Whoever comes back from a coffee finds the server that they had started. Where it would end with its agent, the agent stays,
/// too.
#[tokio::test]
async fn a_server_goes_on_however_long_its_agent_rests() {
    let mut p = Place::by(tempfile::tempdir().unwrap(), Engine::quick).await;
    let blog = p.site("blog");
    let one = p.session("Blog").await;
    p.leaves(one, &blog).await;
    p.w.send(Up::Close { thing: one });
    p.w.wait(RESTS).await;
    assert!(blog.open() && on(&p.w, one) == [blog.port()], "its server is gone");
    p.w.look_at(one).await;
    assert_eq!((p.w.notes(one), blog.starts()), (vec![], 1));
}

/// What a person stops or puts away is named, also what some agents hold so that it would end with them. Such an agent stays as
/// long as that runs.
#[tokio::test]
async fn what_ends_with_an_agent_is_named() {
    let mut p = Place::by(tempfile::tempdir().unwrap(), Engine::quick).await;
    let (till, blog) = (p.site("till"), p.site("blog"));
    let (one, other) = (p.session("Till").await, p.session("Blog").await);
    p.leaves(other, &blog).await;
    p.w.say(one, &format!("holds {}\nsay It runs", till.command())).await;
    p.w.until("the server in the list", |w| on(w, one) == [till.port()]).await;
    p.w.wait(RESTS).await;
    assert!(till.open() && p.w.notes(one).is_empty(), "nobody ended it: {:?}", p.w.notes(one));
    let job = p.w.jobs.iter().find(|it| it.thing == one).unwrap().clone();
    p.w.ok(Act::Job { thing: one, job: job.id, on: false, since: None }).await;
    p.w.until("it stands there as stopped", |w| {
        w.jobs.iter().any(|it| it.id == job.id && it.state == JobState::Stopped)
    })
    .await;
    // Windows takes a program off its list a moment before it closes what that had open.
    p.w.until("its door is shut", |_| !till.open()).await;
    p.w.wait(1_000).await;
    assert_eq!((blog.open(), p.w.notes(other)), (true, vec![]));
    p.settle(other, true).await;
    p.w.until("the line", |w| stopped_lines(w, other) == [format!("Stopped 1 server: {}", blog.port())]).await;
    p.w.until("that is shut, too", |_| !blog.open()).await;
}
