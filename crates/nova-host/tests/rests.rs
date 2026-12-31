//! What the engine does in an hour in which nobody does anything, counted. The hour passes at once: the whole engine runs in the
//! test, on its clock. `tools/rest.py` counts the same in a real one.
#![allow(clippy::unwrap_used)]

use crate::desk;

use crate::terminal::pane::Pane;
use desk::*;
use nova_host::{LOOKED, Limits, Options};
use nova_model::{Act, Get, Got, JobState, Kind, ThingId, Up, WorkspaceId, terminal as term};
use serde_json::json;
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
    time::Duration,
};
use tokio::time::{pause, resume, sleep};

/// The engine with the clocks that people have, and a window.
struct Rest {
    w: Window,
    space: WorkspaceId,
    session: ThingId,
    folder: tempfile::TempDir,
}

/// How often the system was asked what all programs hold.
static WEIGHED: AtomicUsize = AtomicUsize::new(0);

impl Rest {
    async fn new() -> Self {
        Self::with(|_| {}).await
    }

    async fn with(also: impl FnOnce(&mut Options)) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for name in ["at-rest", "gh.asked"] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        let mut options = options(folder.path());
        also(&mut options);
        tokio::spawn(nova_host::run(options));
        while !folder.path().join("host.lock").exists() {
            sleep(Duration::from_millis(5)).await;
        }
        let mut w = Window::open(folder.path());
        let (space, session) = (WorkspaceId::new(), ThingId::new());
        w.ok(Act::MakeWorkspace { id: space, name: "shop".into(), folder: Some(folder.path().display().to_string()) })
            .await;
        w.ok(Act::Make { id: session, workspace: space, kind: Kind::Thread { pick: Some(pick("fine")) }, name: None })
            .await;
        w.look_at(session).await;
        Self { w, space, session, folder }
    }

    /// A shell beside the session, in which nothing runs.
    async fn terminal(&mut self) -> ThingId {
        let id = ThingId::new();
        let shell = Some(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.to_owned());
        self.w.ok(Act::Make { id, workspace: self.space, kind: Kind::Terminal { shell }, name: None }).await;
        self.w.ok(Act::With { id, to: Some(self.session) }).await;
        let size = term::Size { cols: 80, rows: 24 };
        self.w.send(Up::Terminal { thing: id, up: term::TerminalUp::Open { size, front: true, pen: None } });
        self.w.until("its shell", |w| w.screens > 0).await;
        id
    }

    /// The agent leaves a server behind, and its turn ends.
    async fn server(&mut self) -> u16 {
        let site = self.folder.path().join("site");
        std::fs::create_dir(&site).unwrap();
        std::fs::write(site.join("page.html"), "<title>Shop</title>").unwrap();
        let nova = env!("CARGO_BIN_EXE_nova-host");
        self.w.say(self.session, &format!("serve {nova} pretend-server {} http\nsay It runs", site.display())).await;
        let runs = |w: &Window| w.jobs.iter().any(|it| it.state == JobState::Runs && !it.ports.is_empty());
        self.w.until("the server", |w| runs(w) && !w.busy(self.session)).await;
        self.w.jobs[0].ports[0].port
    }

    /// The same with so many of them, in one turn.
    async fn servers(&mut self, many: usize) {
        let nova = env!("CARGO_BIN_EXE_nova-host");
        let line = |n: usize| {
            let site = self.folder.path().join(format!("site-{n}"));
            std::fs::create_dir(&site).unwrap();
            format!("serve {nova} pretend-server {} http\n", site.display())
        };
        let all: String = (0..many).map(line).collect();
        self.w.say(self.session, &format!("{all}say They run")).await;
        let runs = |w: &Window| w.jobs.iter().filter(|it| it.state == JobState::Runs && !it.ports.is_empty()).count();
        self.w.until("the servers", |w| runs(w) == many && !w.busy(self.session)).await;
    }

    /// How long the answers to these take together, on average of ten.
    async fn asks(&mut self, all: &[Get]) -> Duration {
        let mut took = Duration::ZERO;
        for _ in 0..10 {
            // Two that ask within a second or so have the same look.
            sleep(Duration::from_millis(2_100)).await;
            self.w.got.clear();
            let since = std::time::Instant::now();
            all.iter().enumerate().for_each(|(n, get)| self.w.send(Up::Get { id: n as u64, get: get.clone() }));
            self.w.until("the answers", |w| w.got.len() == all.len()).await;
            took += since.elapsed() / 10;
        }
        took
    }

    /// Nobody does anything for an hour. How often all programs were looked through in it.
    async fn hour(&mut self) -> usize {
        // What was only just begun is over.
        self.w.wait(1_500).await;
        let was = LOOKED.load(SeqCst);
        pause();
        sleep(Duration::from_secs(3_600)).await;
        resume();
        let looks = LOOKED.load(SeqCst) - was;
        println!("{looks} looks at all programs in an hour");
        looks
    }
}

/// The server that an agent left goes with the test, also when that is red.
impl Drop for Rest {
    fn drop(&mut self) {
        let site = self.folder.path().join("site");
        let more = (0..40).map(|n| self.folder.path().join(format!("site-{n}")));
        #[cfg(unix)]
        for site in more.chain([site]) {
            let Ok(id) = std::fs::read_to_string(site.join("runs")) else { continue };
            // The number can be somebody else's by now.
            let said = std::process::Command::new("/bin/ps")
                .args(["-o", "command=", "-p", id.trim()])
                .output()
                .unwrap()
                .stdout;
            if String::from_utf8_lossy(&said).contains(&*site.to_string_lossy()) {
                let _ = std::process::Command::new("/bin/kill").args(["-9", id.trim()]).status();
            }
        }
        #[cfg(windows)]
        drop((site, more));
    }
}

pub fn options(folder: &Path) -> Options {
    let mut all = Options {
        folder: folder.into(),
        name: "The computer".into(),
        agents: vec![],
        limits: Limits::default(),
        tools: Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into(), folder.display().to_string()])),
        outside: vec![],
        keys: None,
    };
    nova_host::pretends(&mut all, false);
    all
}

/// Each look reads every program of the computer, and on Windows every port too: it was the most that a Nova at rest did.
#[tokio::test]
async fn an_hour_beside_a_terminal_that_waits_has_few_looks_at_the_programs() {
    let mut it = Rest::new().await;
    it.terminal().await;
    let looks = it.hour().await;
    assert!(looks <= 150, "{looks} looks in an hour in which nothing happened");
}

#[tokio::test]
async fn an_hour_beside_a_server_that_runs_has_few_looks_at_the_programs() {
    let mut it = Rest::new().await;
    it.server().await;
    let looks = it.hour().await;
    assert!(looks <= 150, "{looks} looks in an hour in which nothing happened");
}

/// What each of 40 servers holds is asked of the real system. "Before" is what a window could ask until now: what runs there,
/// and what each takes, for which the engine looks twice. It did not say who was asked for something.
/// `cargo nextest run -p nova-host --run-ignored all -E 'test(what_it_costs_to_weigh)' --no-capture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, of a minute"]
async fn what_it_costs_to_weigh_forty_servers() {
    let mut it = Rest::with(|it| it.limits.programs = Limits::default().programs).await;
    println!("| servers | before, one answer | now, one answer |");
    println!("|---|---|---|");
    it.servers(40).await;
    let before = it.asks(&[Get::Running, Get::Takes { disk: false }]).await;
    let now = it.asks(&[Get::Holds]).await;
    let Some(Got::Holds(all)) = it.w.got.first() else { panic!("{:?}", it.w.got) };
    println!("| {} | {} ms | {} ms |", all.len(), before.as_millis(), now.as_millis());
    assert!(all.len() == 40 && all.iter().all(|it| it.mega > 0), "{all:?}");
    assert!(now < before, "{now:?} {before:?}");
}

/// Nobody looks at a list of what runs. Then the system is asked what that holds once in ten minutes, and not at all while
/// nothing runs.
#[tokio::test]
async fn in_an_hour_of_rest_what_runs_is_weighed_six_times() {
    let counted = |it: &mut Options| {
        it.limits.programs = || {
            WEIGHED.fetch_add(1, SeqCst);
            vec![]
        }
    };
    let mut it = Rest::with(counted).await;
    for (server, most) in [(false, 0..=0), (true, 5..=7)] {
        if server {
            it.server().await;
        }
        it.w.wait(1_500).await;
        let was = WEIGHED.load(SeqCst);
        pause();
        for _ in 0..60 {
            nova_store::AHEAD.fetch_add(60_000, SeqCst);
            sleep(Duration::from_secs(60)).await;
        }
        resume();
        let times = WEIGHED.load(SeqCst) - was;
        println!("{times} times in an hour, with a server: {server}");
        assert!(most.contains(&times), "{times} times in an hour, with a server: {server}");
    }
}

/// After some minutes of rest the next look by itself may be a minute away. Whoever waits for a server hears of its end as before.
#[tokio::test]
async fn the_end_of_what_an_agent_left_is_told_at_once_also_after_a_long_rest() {
    let mut it = Rest::new().await;
    let port = it.server().await;
    it.hour().await;
    let runs = std::fs::read_to_string(it.folder.path().join("site/runs")).unwrap();
    ends(runs.trim());
    let began = std::time::Instant::now();
    it.w.until("that it ended", |w| w.jobs.iter().all(|it| it.state != JobState::Runs)).await;
    assert!(began.elapsed() < Duration::from_secs(5), "{:?} until it was told that {port} ended", began.elapsed());
}

/// And one that is started in a terminal that rested for so long is there as soon as before.
#[tokio::test]
async fn a_server_started_in_a_terminal_that_rested_is_seen_at_once() {
    let mut it = Rest::new().await;
    let terminal = it.terminal().await;
    it.hour().await;
    let site = it.folder.path().join("site");
    std::fs::create_dir(&site).unwrap();
    std::fs::write(site.join("page.html"), "<title>Shop</title>").unwrap();
    let mut pane = Pane::open(it.folder.path(), terminal);
    pane.until("its screen", |it| it.copy.now.is_some()).await;
    let began = std::time::Instant::now();
    pane.write(&format!("{} pretend-server {} http\r", env!("CARGO_BIN_EXE_nova-host"), site.display()));
    it.w.until("the server", |w| w.jobs.iter().any(|it| it.terminal == Some(terminal) && !it.ports.is_empty())).await;
    assert!(began.elapsed() < Duration::from_secs(8), "{:?} until it was seen", began.elapsed());
}

/// The shell shows the line before it starts anything, here only when the look for that is over, so that one comes too early. And
/// this server says nothing itself.
#[tokio::test]
async fn a_server_that_says_nothing_is_seen_as_soon_in_a_terminal_that_rested() {
    let mut it = Rest::new().await;
    let terminal = it.terminal().await;
    let site = it.folder.path().join("site");
    std::fs::create_dir(&site).unwrap();
    std::fs::write(site.join("page.html"), "<title>Shop</title>").unwrap();
    let server = format!("{} pretend-server {} http", env!("CARGO_BIN_EXE_nova-host"), site.display());
    let now = it.folder.path().join("now");
    let line = if cfg!(windows) {
        format!("for /l %i in (1,0,2) do @if exist {} {server} >nul 2>&1\r", now.display())
    } else {
        format!("while [ ! -e {} ]; do :; done; {server} >/dev/null 2>&1\r", now.display())
    };
    let runs = |w: &Window| w.jobs.iter().any(|it| it.terminal == Some(terminal) && !it.ports.is_empty());
    for time in 1..=3 {
        it.hour().await;
        let mut pane = Pane::open(it.folder.path(), terminal);
        pane.until("its screen", |it| it.copy.now.is_some()).await;
        let was = LOOKED.load(SeqCst);
        pane.write(&line);
        it.w.until("the look for what the shell shows", |_| LOOKED.load(SeqCst) > was).await;
        std::fs::write(&now, "").unwrap();
        let began = std::time::Instant::now();
        it.w.until("the server", runs).await;
        assert!(began.elapsed() < Duration::from_secs(8), "{time}: {:?} until it was seen", began.elapsed());
        std::fs::remove_file(&now).unwrap();
        pane.write("\u{3}");
        it.w.until("that it ended", |w| !runs(w)).await;
    }
}

/// A build starts one program after the other, and one of them has always just ended. Then the computer has the most to do.
#[tokio::test]
async fn a_command_that_starts_many_short_ones_is_looked_at_no_more_often_than_every_two_seconds() {
    let mut it = Rest::new().await;
    let terminal = it.terminal().await;
    let mut pane = Pane::open(it.folder.path(), terminal);
    pane.until("its screen", |it| it.copy.now.is_some()).await;
    pane.write(if cfg!(windows) {
        "for /l %i in (1,1,1000) do @ping -n 1 127.0.0.1 >nul\r"
    } else {
        "while :; do sleep 0.1; done\r"
    });
    it.w.wait(2_000).await;
    let was = LOOKED.load(SeqCst);
    it.w.wait(10_000).await;
    let looks = LOOKED.load(SeqCst) - was;
    assert!(looks <= 6, "{looks} looks in ten seconds");
}

/// With nobody there it looks seldom, so what a window gets first may be old.
#[tokio::test]
async fn a_window_that_comes_after_a_long_rest_sees_what_runs_now() {
    let mut it = Rest::new().await;
    it.server().await;
    let there = std::mem::replace(&mut it.w, Window::open(it.folder.path()));
    drop(there);
    it.hour().await;
    let was = LOOKED.load(SeqCst);
    let mut w = Window::open(it.folder.path());
    w.wait(1_500).await;
    assert!(LOOKED.load(SeqCst) > was, "it has the list of up to a minute ago");
}

/// A Nova that was killed in the middle leaves a packed project or a copy of all talks, and nobody ever took those away.
#[tokio::test]
async fn in_an_hour_of_rest_goes_what_a_killed_nova_left() {
    let mut it = Rest::new().await;
    let day = std::time::SystemTime::now() - Duration::from_secs(30 * 24 * 3_600);
    let makes = |at: std::path::PathBuf, old: bool| {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, "left").unwrap();
        if old {
            std::fs::File::options().write(true).open(&at).unwrap().set_modified(day).unwrap();
        }
        at
    };
    let (at, name) = (it.folder.path(), "0123456789abcdef0123456789abcdef");
    let old = [makes(at.join(format!("brought/.{name}.bundle")), true)];
    let new = [
        makes(at.join(format!("brought/.{}.bundle", name.replace('0', "1"))), false),
        makes(at.join("brought/mine.bundle"), true),
    ];
    #[cfg(unix)]
    let old = {
        // What the person says in it is in there, so it is the first that should go.
        let copy = std::env::temp_dir().join(format!("nova-check-{}", uuid::Uuid::now_v7().as_fields().0));
        std::fs::create_dir(&copy).unwrap();
        std::fs::write(copy.join("nova.db"), "talks").unwrap();
        std::fs::File::open(&copy).unwrap().set_modified(day).unwrap();
        old.into_iter().chain([copy]).collect::<Vec<_>>()
    };
    it.hour().await;
    assert!(old.iter().all(|it| !it.exists()), "{old:?} stay for ever");
    assert!(new.iter().all(|it| it.exists()), "somebody may still need one of {new:?}");
}

/// Each state of each file that an agent changed was kept for ever. `nova-changes` says which of them somebody can still ask for.
#[tokio::test]
async fn in_an_hour_of_rest_goes_a_state_of_a_file_that_no_turn_remembers() {
    let mut it = Rest::new().await;
    let one = |folder: &str, days: u64| {
        let at =
            it.folder.path().join("changes/one/objects").join(folder).join("0123456789abcdef0123456789abcdef012345");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, "a state").unwrap();
        let then = std::time::SystemTime::now() - Duration::from_secs(days * 24 * 3_600);
        std::fs::File::options().write(true).open(&at).unwrap().set_modified(then).unwrap();
        at
    };
    let (old, young) = (one("ab", 15), one("cd", 13));
    it.hour().await;
    assert!(!old.exists() && young.exists());
}

/// By its number, as anybody on this computer can.
fn ends(program: &str) {
    let done = if cfg!(windows) {
        std::process::Command::new("taskkill").args(["/F", "/PID", program]).output()
    } else {
        std::process::Command::new("/bin/kill").args(["-9", program]).output()
    };
    assert!(done.unwrap().status.success(), "{program} was there");
}

/// `gh` is a program that starts, asks and ends. It was asked for the cards and once more for the Inbox.
#[tokio::test]
async fn github_is_asked_once_for_the_cards_and_the_inbox_and_seldom_when_nobody_is_signed_in() {
    let mut it = Rest::new().await;
    let asked = |it: &Rest| std::fs::read_to_string(it.folder.path().join("gh.asked")).unwrap().lines().count();
    let nobody = json!({"data": {"asked": {"nodes": []}, "mine": {"nodes": []}}, "involves": []});
    let says = |it: &Rest, what: &serde_json::Value| {
        std::fs::write(it.folder.path().join("gh.json"), what.to_string()).unwrap();
    };
    says(&it, &nobody);
    let was = asked(&it);
    it.hour().await;
    let signed_in = asked(&it) - was;
    // They sign out: the first look after that says so.
    says(&it, &json!({"does": "out"}));
    it.hour().await;
    let was = asked(&it);
    it.hour().await;
    let signed_out = asked(&it) - was;
    println!("{signed_in} times signed in, and {signed_out} signed out");
    assert!(signed_in <= 41 && signed_out <= 7, "{signed_in} times signed in, and {signed_out} signed out");
}

/// Git itself writes a file for each of its processes.
#[tokio::test]
async fn an_hour_in_a_project_starts_no_git() {
    let mut it = Rest::new().await;
    let calls = tempfile::tempdir().unwrap();
    // Safety: each test has a program of its own, and nothing else in it asks for this name.
    unsafe { std::env::set_var("GIT_TRACE2_EVENT", calls.path()) };
    // Ten sessions have worked in a project. Not in the folder of the engine: there each turn notes what the one before it left.
    let (shop, space) = (tempfile::tempdir().unwrap(), WorkspaceId::new());
    let folder = Some(shop.path().display().to_string());
    it.w.ok(Act::MakeWorkspace { id: space, name: "ten".into(), folder }).await;
    for n in 0..10 {
        let session = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick("fine")) };
        it.w.ok(Act::Make { id: session, workspace: space, kind, name: None }).await;
        it.w.look_at(session).await;
        it.w.say(session, &format!("edit {n}.txt one\nsay Done")).await;
        it.w.ended(session, 1).await;
        assert!(shop.path().join(format!("{n}.txt")).exists());
    }
    // A turn is over for the person before a slow git has noted it. This clock stands still until that is done.
    pause();
    sleep(Duration::from_secs(1)).await;
    resume();
    // The names begin with the time, so they stand in their order.
    let all = || {
        let all = std::fs::read_dir(calls.path()).unwrap().map(|it| it.unwrap().path());
        all.collect::<std::collections::BTreeSet<_>>()
    };
    let was = all();
    assert!(!was.is_empty(), "the turn itself asked git");
    it.hour().await;
    let asked = |at: &std::path::PathBuf| {
        let text = std::fs::read_to_string(at).unwrap();
        let line = text.lines().find(|it| it.contains(r#""event":"start""#)).unwrap_or_default();
        serde_json::from_str::<serde_json::Value>(line)
            .map_or(at.display().to_string(), |it| format!("{} {}", it["time"], it["argv"]))
    };
    let since: Vec<_> = all().difference(&was).map(asked).collect();
    assert!(since.is_empty(), "{since:#?} after {:?}", was.last().map(asked));
}
