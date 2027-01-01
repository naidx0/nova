//! Real shells in the real host program, and windows that come, break off and come back.
#![allow(clippy::unwrap_used)]

use crate::desk;
#[path = "desk/pane.rs"]
pub(crate) mod pane;

use desk::*;
use nova_link::{Later, Local, Road, Stream};
use nova_model::{terminal::Does, terminal::*, *};
use pane::{Pane, SIZE};
use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    task::{Context, Poll},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    time::Instant,
};
use uuid::Uuid;

#[cfg(windows)]
const GIT: &str = "C:/Program Files/Git/bin/bash.exe";

/// By chance, but the same each time.
struct Luck(u64);

impl Luck {
    fn next(&mut self, below: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % below
    }
}

/// A road that breaks off after some bytes, in the middle of whatever is on it.
struct Cut {
    road: Local,
    /// How many bytes this one carries.
    left: Box<dyn Fn() -> u64 + Send + Sync>,
    cuts: Arc<AtomicU64>,
    /// No more of it.
    calm: Arc<AtomicBool>,
}

impl Road for Cut {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let stream = self.road.dial().await?;
            let left = (self.left)() as i64;
            self.cuts.fetch_add(1, Relaxed);
            Ok(Box::new(Short { stream, left, calm: self.calm.clone() }) as Box<dyn Stream>)
        })
    }
}

struct Short {
    stream: Box<dyn Stream>,
    left: i64,
    calm: Arc<AtomicBool>,
}

impl Short {
    fn passed(&mut self, bytes: usize) -> io::Result<()> {
        self.left -= bytes as i64;
        let cut = self.left < 0 && !self.calm.load(Relaxed);
        if cut { Err(io::ErrorKind::ConnectionReset.into()) } else { Ok(()) }
    }
}

impl AsyncRead for Short {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let done = std::task::ready!(Pin::new(&mut self.stream).poll_read(cx, buf));
        let bytes = buf.filled().len() - before;
        Poll::Ready(done.and_then(|()| self.passed(bytes)))
    }
}

impl AsyncWrite for Short {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        // A part of it still goes through.
        let part = if self.calm.load(Relaxed) { buf.len() } else { buf.len().min(self.left.max(1) as usize) };
        let done = std::task::ready!(Pin::new(&mut self.stream).poll_write(cx, &buf[..part]));
        Poll::Ready(done.and_then(|bytes| self.passed(bytes).map(|()| bytes)))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

/// On Windows its own shell: programs in Git Bash stop reading or crawl when much is typed at once, in any terminal
/// (runtime 3.6.5, measured on a bare console).
pub(crate) fn sh() -> Kind {
    Kind::Terminal { shell: Some(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" }.into()) }
}

/// Puts what is typed into the file, until the end of it is typed.
fn keep(file: &Path) -> String {
    let file = file.display();
    if cfg!(windows) { format!("echo go& copy con \"{file}\"\r") } else { format!("echo go; cat > '{file}'\r") }
}

const END: &str = if cfg!(windows) { "\u{1a}\r" } else { "\u{4}" };

/// What was typed into it, whatever ends its lines.
fn kept(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_default().replace("\r\n", "\n")
}

/// With a prompt that is the same everywhere.
async fn desk() -> (tempfile::TempDir, Engine, Window, Pane) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.make(sh()).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.write(if cfg!(windows) { "prompt $G& cls\r" } else { "PS1='> '; clear\r" });
    pane.until("a clean prompt", |p| p.screen().trim() == ">").await;
    (folder, host, window, pane)
}

/// The engine ends as for an update, and what is on the screen goes into its file at once.
async fn makes_room(folder: &Path, host: &mut Engine) {
    let me = std::env::current_exe().unwrap();
    let mut asks = crate::leave::Asks::of(folder, &me).await;
    asks.say(&me, true);
    asks.until(Stays::Leaves).await;
    assert!(host.over().success());
}

#[tokio::test]
#[cfg(unix)]
async fn a_shell_answers_and_its_screen_is_there_for_the_next_window() {
    let (folder, _host, _w, mut pane) = desk().await;
    pane.write("echo one $((40 + 2)); tty\r");
    pane.sees("one 42").await;
    pane.sees("/dev/").await;
    pane.until("the prompt after tty", |p| p.screen().ends_with('>')).await;
    let before = pane.screen();
    let thing = pane.thing;
    drop(pane);
    let mut next = Pane::open(folder.path(), thing);
    next.until("the whole screen", |p| p.screen() == before).await;
    assert_eq!(next.frames, 1, "it came in one piece");
}

#[tokio::test]
#[cfg(unix)]
async fn what_runs_in_a_shell_stands_behind_the_window() {
    let (_folder, _host, _w, mut pane) = desk().await;
    let own = std::process::Command::new("ps").args(["-o", "nice=", "-p", &std::process::id().to_string()]).output();
    let own: i32 = String::from_utf8(own.unwrap().stdout).unwrap().trim().parse().unwrap();
    pane.write("echo stands $(ps -o nice= -p $$)\r");
    pane.sees(&format!("stands {}", own + 5)).await;
}

#[tokio::test]
#[cfg(windows)]
async fn what_runs_in_a_shell_stands_behind_the_window() {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_QUERY_INFORMATION};
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSetInformationProcess(it: HANDLE, what: i32, value: *const u32, long: u32) -> i32;
        fn NtQueryInformationProcess(it: HANDLE, what: i32, value: *mut u32, long: u32, said: *mut u32) -> i32;
    }
    /// `ProcessIoPriority`. The usual is 2.
    const DISK: i32 = 33;
    // Our own builds stand behind already, and what this starts would, too.
    // SAFETY: this program itself, and the value has the size the call asks for.
    unsafe { NtSetInformationProcess(GetCurrentProcess(), DISK, &2, 4) };
    let (folder, _host, _w, mut pane) = desk().await;
    let file = folder.path().join("own");
    let program = format!("Set-Content '{}' $PID; echo is there; Start-Sleep 20", file.display());
    pane.write(&format!("powershell -NoProfile -Command \"{program}\"\r"));
    pane.sees("is\nthere").await;
    let id = std::fs::read_to_string(file).unwrap().trim().parse().unwrap();
    let mut disk = 9;
    // SAFETY: the handle is closed, and the value has the size the call asks for.
    unsafe {
        let program = OpenProcess(PROCESS_QUERY_INFORMATION, 0, id);
        NtQueryInformationProcess(program, DISK, &mut disk, 4, std::ptr::null_mut());
        CloseHandle(program);
    }
    assert_eq!(disk, 1);
}

/// A Mac gives a program 256 files, and each agent and each terminal takes some of them.
#[tokio::test]
#[cfg(unix)]
async fn an_engine_has_room_for_more_files_than_a_mac_gives_it() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let most = getrlimit(Resource::Nofile).maximum;
    setrlimit(Resource::Nofile, Rlimit { current: Some(256), maximum: most }).unwrap();
    let (_folder, _host, _w, mut pane) = desk().await;
    pane.write("echo room $(ulimit -n)\r");
    pane.sees(&format!("room {}", most.map_or(10_240, |most| most.min(10_240)))).await;
}

/// Types while the connection breaks again and again. The file says what arrived; a second window says what there is
/// to see.
#[tokio::test(flavor = "multi_thread")]
async fn a_storm_loses_and_doubles_no_letter() {
    let storms = [7, 1_234_567, 99_991].map(|seed| tokio::spawn(storm(seed)));
    for storm in storms {
        storm.await.unwrap();
    }
}

async fn storm(seed: u64) {
    let (folder, _host, _w, calm) = desk().await;
    let (cuts, still) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
    let luck = Mutex::new(Luck(seed));
    let road = Cut {
        road: Local::of(folder.path()).unwrap(),
        left: Box::new(move || 3_000 + luck.lock().unwrap().next(50_000)),
        cuts: cuts.clone(),
        calm: still.clone(),
    };
    let mut pane = Pane::by(road, calm.thing, SIZE);
    drop(calm);
    let file = folder.path().join("typed");
    // Typed too early, it would go through the shell's own line editor.
    pane.write(&keep(&file));
    pane.sees("\ngo").await;
    pane.wait(50).await;
    let mut luck = Luck(seed ^ 0xabcdef);
    let mut all = String::new();
    for i in 0..1500 {
        let line = format!("{i} {}", "x".repeat(luck.next(60) as usize));
        // In two parts, as from a keyboard.
        let (a, b) = line.split_at(luck.next(line.len() as u64) as usize);
        pane.write(a);
        pane.write(b);
        pane.write("\r");
        all += &line;
        all.push('\n');
        if luck.next(8) == 0 {
            pane.wait(luck.next(12)).await;
        }
    }
    pane.write(END);
    let there = || kept(&file);
    // However slow the computer is: as long as letters arrive, it goes on.
    let (mut had, mut quiet) = (0, Instant::now() + LONG_ENOUGH);
    while had < all.len() && Instant::now() < quiet {
        pane.wait(50).await;
        let has = there().len();
        if has > had {
            (had, quiet) = (has, Instant::now() + LONG_ENOUGH);
        }
    }
    let got = there();
    let same = got.bytes().zip(all.bytes()).take_while(|(a, b)| a == b).count();
    let (typed, arrived, cuts) = (all.len(), got.len(), cuts.load(Relaxed));
    assert!(
        got == all,
        "seed {seed}: typed {typed} letters, {arrived} arrived, {same} of them right, {cuts} cuts: {:?}",
        got.get(same.saturating_sub(20)..same + 20)
    );
    pane.write("echo end\r");
    pane.sees("\nend\n").await;
    still.store(true, Relaxed);
    pane.wait(100).await;
    let mut fresh = Pane::open(folder.path(), pane.thing);
    fresh.sees("\nend\n").await;
    assert_eq!(pane.screen(), fresh.screen(), "seed {seed}: both see the same");
    println!("seed {seed}: {} letters, {cuts} connections", all.len());
    assert!(cuts >= 5, "seed {seed}: only {cuts} connections");
}

/// A paste is longer than any one connection lives.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_paste_arrives_over_a_line_that_never_holds_long_enough_for_all_of_it() {
    let (folder, _host, _w, calm) = desk().await;
    let cuts = Arc::new(AtomicU64::new(0));
    let road = Cut {
        road: Local::of(folder.path()).unwrap(),
        left: Box::new(|| 30_000),
        cuts: cuts.clone(),
        calm: Arc::default(),
    };
    let mut pane = Pane::by(road, calm.thing, SIZE);
    drop(calm);
    let file = folder.path().join("pasted");
    pane.write(&keep(&file));
    pane.sees("\ngo").await;
    pane.wait(500).await;
    let line = "x".repeat(59);
    pane.write(&format!("{line}\r").repeat(1_500));
    pane.write(END);
    let all = format!("{line}\n").repeat(1_500);
    let there = || kept(&file);
    let end = Instant::now() + LONG_ENOUGH;
    while there().len() < all.len() && Instant::now() < end {
        pane.wait(50).await;
    }
    let (arrived, cuts) = (there().len(), cuts.load(Relaxed));
    assert!(there() == all, "{arrived} of {} letters arrived over {cuts} connections", all.len());
    assert!(cuts >= 3, "only {cuts} connections");
}

#[tokio::test]
#[cfg(unix)]
async fn a_program_that_was_cut_off_with_the_engine_says_so_and_enter_starts_a_new_shell() {
    let (_folder, mut host, _w, mut pane) = desk().await;
    pane.write("echo pid $$ kept; sleep 300\r");
    pane.until("the number", |p| p.screen().contains("\npid ")).await;
    let screen = pane.screen();
    let pid = screen.split("\npid ").nth(1).unwrap().split(' ').next().unwrap().to_owned();
    // It is written half a second after it changed, at most every five.
    pane.wait(5_800).await;
    host.kill_and_start();
    pane.until("the words of its end", |p| p.copy.now.as_ref().is_some_and(|now| now.ended.is_some())).await;
    assert_eq!(pane.screen(), screen, "what was on it is still there");
    assert!(pane.copy.now.as_ref().unwrap().ended.as_ref().unwrap().contains("this terminal with it"));
    // The system tells it that its terminal is gone, and on a busy computer it takes a moment to end.
    let alive = || {
        std::process::Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    pane.until("the old shell has gone too", |_| !alive()).await;
    pane.write("echo lost\r");
    let again = pane.copy.again();
    pane.say(again);
    // Typed before its prompt is there, the answer would stand behind the prompt and not in a line of its own.
    pane.until("a new shell", |p| {
        p.copy.now.as_ref().is_some_and(|now| now.ended.is_none()) && p.screen().trim_end().ends_with(['$', '#', '%'])
    })
    .await;
    pane.write("echo new $((1 + 1))\r");
    pane.sees("\nnew 2").await;
    assert!(pane.screen().contains(&format!("pid {pid} kept")), "above it stands what was");
    assert!(!pane.screen().contains("lost"), "what was typed for the dead one goes nowhere");
}

/// The engine ends the hard way. What runs in front of a shell and behind it ends too, and one that has only begun.
#[tokio::test]
#[cfg(unix)]
async fn a_killed_engine_leaves_no_shell_and_nothing_that_it_started() {
    let (folder, mut host, mut w, mut pane) = desk().await;
    // A number of its own, so that this test finds only what is its own.
    let long = 300_000 + std::process::id();
    pane.write(&format!("sleep {long} & sleep {long}.5\r"));
    let ids = |what: &str| -> Vec<String> {
        let all = std::process::Command::new("pgrep").args(["-f", what]).output().unwrap().stdout;
        String::from_utf8(all).unwrap().lines().map(str::to_owned).collect()
    };
    let found = |what: &str| ids(what).len();
    // The whole line of each, so it is nobody else's.
    let sleeps = format!(r"^sleep {long}(\.[57])?$");
    // The second begins after the last word of the shell, so nothing that comes from there says when to look.
    let until = Instant::now() + LONG_ENOUGH;
    while found(&sleeps) != 2 {
        assert!(Instant::now() < until, "never came: both\n{}", pane.screen());
        pane.wait(50).await;
    }
    let begins = format!(r"^/bin/sh -c sleep {long}\.7; true$");
    for _ in 0..4 {
        w.make(Kind::Terminal { shell: Some(format!("/bin/sh -c 'sleep {long}.7; true'")) }).await;
    }
    host.kill();
    let until = Instant::now() + std::time::Duration::from_secs(10);
    while found(&sleeps) + found(&begins) > 0 && Instant::now() < until {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let left = (found(&sleeps), found(&begins));
    for id in [ids(&sleeps), ids(&begins)].concat() {
        _ = std::process::Command::new("/bin/kill").args(["-9", &id]).status();
    }
    assert_eq!(left, (0, 0));
    drop(folder);
}

/// The engine is another one after an update, and nothing ran in the shell: one types on where one was.
#[tokio::test]
#[cfg(unix)]
async fn a_shell_that_waited_comes_back_by_itself_in_its_folder_with_its_words_above() {
    let (folder, mut host, _w, mut pane) = desk().await;
    let apart = tempfile::tempdir().unwrap();
    let place = nova_model::files::real(apart.path()).unwrap();
    pane.write(&format!("cd '{}'; echo was $((40 + 2))\r", place.display()));
    pane.until("the next line to type in", |p| p.screen().contains("\nwas 42") && p.screen().ends_with('>')).await;
    makes_room(folder.path(), &mut host).await;
    // As an engine from before this kept it. Somebody looked from outside where the shell is.
    let file = std::fs::read_dir(folder.path().join("terminals")).unwrap().next().unwrap().unwrap().path();
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    kept["folder"] = serde_json::Value::Null;
    kept.as_object_mut().unwrap().remove("busy");
    std::fs::write(&file, kept.to_string()).unwrap();
    nova_host::keep_places(folder.path(), vec![place.clone()]);
    host.start_again();
    pane.until("a new shell", |p| p.screen().trim_end().ends_with(['$', '#', '%'])).await;
    pane.write("pwd; echo new $((1 + 1))\r");
    pane.sees("\nnew 2").await;
    let screen = pane.screen();
    assert!(screen.contains("\nwas 42"), "{screen}");
    assert!(screen.contains(&format!("\n{}", place.display())), "{screen}");
}

/// A window that asks for commands of Nova and looks at no terminal.
struct Asks(Raw, ThingId);

impl Asks {
    async fn open(folder: &Path, w: &mut Window, shell: Kind) -> Self {
        let raw = Raw::open(folder).await;
        raw.say(&Up::Watch { since: None });
        Self(raw, w.make(shell).await)
    }

    fn runs(&self, id: Uuid, command: &str) {
        self.0.say(&Up::Get { id: 1, get: Get::Runs { thing: self.1, id, command: command.into() } });
    }

    /// The next word about this one that says so.
    async fn until(&mut self, of: Uuid, what: Does) -> Vec<String> {
        loop {
            if let Down::Does { id, is, said, .. } = self.0.hear().await
                && id == of
            {
                if is == what {
                    return said;
                }
                assert!(is == Does::Goes || is == Does::Asks, "{is:?} and not {what:?}: {said:?}");
            }
        }
    }
}

/// In a shell, and beside it runs what the profile started.
#[cfg(windows)]
const LEAVES: &str = "powershell.exe -NoProfile -NoExit -Command \"Start-Process ping -ArgumentList '-n 90 127.0.0.1' -WindowStyle Hidden\"";

const NAP: &str = if cfg!(windows) { "ping -n 2 127.0.0.1 >nul& echo Two" } else { "/bin/sleep 1; echo Two" };

/// Windows puts a program of its Store into a job of its own. What a command of the terminal tool left there went on after the
/// command, and after its terminal. In a shell in which the person types it is theirs.
#[tokio::test]
#[cfg(windows)]
async fn what_a_command_runs_from_the_store_of_windows_ends_with_it() {
    let (folder, _host, mut w, mut pane) = desk().await;
    let fake = Path::new(env!("CARGO_BIN_EXE_nova-host")).with_file_name("fake-claude.exe");
    assert!(fake.exists(), "first: cargo build -p nova-agents --bins");
    let lives = |id: u32| nova_agents::runs::born(id).is_some();
    let number =
        |pane: &Pane| pane.screen().split_whitespace().find_map(|it| it.parse::<u32>().ok()).filter(|it| *it > 9);
    pane.write(&format!("\"{}\" store goes\r", fake.display()));
    pane.until("its number", |it| number(it).is_some()).await;
    let theirs = number(&pane).unwrap();
    let mut left = vec![];
    for how in ["goes", "stays"] {
        let shell = Some(format!("cmd /d /c \"{}\" store {how}", fake.display()));
        let thing = w.make(Kind::Terminal { shell }).await;
        let mut pane = Pane::open(folder.path(), thing);
        pane.until("its number", |it| number(it).is_some()).await;
        let id = number(&pane).unwrap();
        if how == "stays" {
            assert!(lives(id), "it has just begun");
            w.ok(Act::Delete { id: thing }).await;
        }
        let end = Instant::now() + std::time::Duration::from_secs(8);
        while lives(id) && Instant::now() < end {
            w.wait(20).await;
        }
        left.extend(lives(id).then_some((how, id)));
    }
    let still = lives(theirs);
    for id in left.iter().map(|it| it.1).chain([theirs]) {
        _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
    }
    assert_eq!((left, still), (vec![], true));
}

/// Git Bash by its path, or a shell with a word behind it, is one to type in. What the person started there is in no job of Nova's
/// after three seconds, as in any other: it goes on when they close the terminal.
#[tokio::test]
#[cfg(windows)]
async fn what_the_person_started_in_any_shell_goes_on_when_they_close_it() {
    let (folder, _host, mut w, _pane) = desk().await;
    let types = "powershell -NoProfile -Command \"'id' + '=' + (Start-Process ping -ArgumentList '-n 90 127.0.0.1' \
                 -WindowStyle Hidden -PassThru).Id\"\r";
    let mut ended = vec![];
    for shell in ["powershell.exe", "powershell.exe -NoProfile", GIT] {
        let thing = w.make(Kind::Terminal { shell: Some(shell.into()) }).await;
        let mut pane = Pane::open(folder.path(), thing);
        pane.until("a prompt", |it| it.screen().trim_end().ends_with(['>', '$'])).await;
        w.wait(5_000).await;
        pane.write(types);
        let number = |it: &Pane| it.screen().lines().find_map(|it| it.trim().strip_prefix("id=")?.parse::<u32>().ok());
        pane.until("its number", |it| number(it).is_some()).await;
        let id = number(&pane).unwrap();
        w.ok(Act::Delete { id: thing }).await;
        w.wait(3_000).await;
        if nova_agents::runs::born(id).is_none() {
            ended.push(shell);
        }
        _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
    }
    assert!(ended.is_empty(), "it ended with these, and with the others it goes on: {ended:?}");
}

/// Somebody pressed Install and went to another tab. No window has this terminal open, and its end is heard all the same.
#[tokio::test]
async fn the_end_of_a_command_of_nova_is_told_though_nobody_looks() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut nova = Asks::open(folder.path(), &mut w, sh()).await;
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    nova.runs(one, NAP);
    let began = Instant::now();
    // The others wait for the first, each in its turn.
    nova.runs(two, "echo Three");
    let three = Uuid::now_v7();
    nova.runs(three, "echo Four");
    assert_eq!(nova.until(one, Does::Over).await, ["Two"]);
    assert!(began.elapsed().as_millis() > 900, "it was still at it");
    assert_eq!(nova.until(two, Does::Over).await, ["Three"]);
    assert_eq!(nova.until(three, Does::Over).await, ["Four"]);
}

/// The command ended at the edge of the window, and what it said was taken for the rest of it: a sign-out that failed was one
/// that worked.
#[tokio::test]
#[cfg(unix)]
async fn what_a_command_says_is_told_however_wide_the_window_is() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut wrong = vec![];
    for cols in 28..=38 {
        let mut nova = Asks::open(folder.path(), &mut w, sh()).await;
        let mut pane = Pane::by(Local::of(folder.path()).unwrap(), nova.1, Size { cols, rows: 24 });
        pane.until("the prompt", |p| !p.screen().trim().is_empty()).await;
        let id = Uuid::now_v7();
        nova.runs(id, "echo one two three four five >&2");
        let said = nova.until(id, Does::Over).await;
        if said != ["one two three four five"] {
            wrong.push((cols, said, pane.screen()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The prompt of a shell takes its row to the last place, and the cursor stands on the next one. An install, an update or a
/// sign-out had run, and Nova went on saying that it works.
#[tokio::test]
#[cfg(unix)]
async fn a_command_ends_where_the_prompt_is_as_wide_as_the_window() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let shell = folder.path().join("wide");
    std::fs::write(&shell, format!("#!/bin/sh\nPS1='{}$ ' exec bash --norc --noprofile -i\n", "a".repeat(70))).unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut wrong = vec![];
    for cols in [35, 36, 37, 72] {
        let kind = Kind::Terminal { shell: Some(shell.display().to_string()) };
        let mut nova = Asks::open(folder.path(), &mut w, kind).await;
        let mut pane = Pane::by(Local::of(folder.path()).unwrap(), nova.1, Size { cols, rows: 24 });
        pane.until("the prompt", |p| p.screen().contains('$')).await;
        for (command, says) in [("echo one two", "one two"), ("/bin/echo three", "three")] {
            let id = Uuid::now_v7();
            nova.runs(id, command);
            let said = tokio::time::timeout(std::time::Duration::from_secs(12), nova.until(id, Does::Over)).await;
            if said.as_deref() != Ok(&[says.to_owned()]) {
                wrong.push((cols, command, format!("{said:?}"), pane.screen()));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// In the shell that a new terminal has there, in the two others, and in one whose profile left a program running, as an agent
/// for keys. Git's is a small program that has the shell under it, so something always ran in it and nothing was ever typed.
#[tokio::test(flavor = "multi_thread")]
#[cfg(windows)]
async fn a_command_of_nova_runs_and_ends_in_each_shell_of_windows() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut wrong = vec![];
    for shell in [None, Some("powershell.exe"), Some("cmd.exe"), Some(GIT), Some(LEAVES)] {
        let mut nova = Asks::open(folder.path(), &mut w, Kind::Terminal { shell: shell.map(Into::into) }).await;
        // As an installer goes: another program, that says something on the way and is quiet for longer than a prompt is.
        for n in 1..=2 {
            let (id, began) = (Uuid::now_v7(), Instant::now());
            nova.runs(
                id,
                "powershell -NoProfile -Command \"Write-Host -NoNewline Half; Start-Sleep 4; Write-Host Done\"",
            );
            let said = tokio::time::timeout(std::time::Duration::from_secs(25), nova.until(id, Does::Over)).await;
            let took = began.elapsed().as_millis();
            println!("{shell:?} {n}: {said:?} after {took} ms");
            if said.as_deref() != Ok(&["HalfDone".to_owned()]) || took < 4000 {
                wrong.push(format!("{shell:?} {n}: {said:?} after {took} ms"));
                break;
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What the profile left there is no command. One of the person's in front of it is, and says nothing for longer than a prompt
/// stands: neither the command that comes then nor the one that waits behind theirs gets into it.
#[tokio::test(flavor = "multi_thread")]
#[cfg(windows)]
async fn a_command_of_nova_waits_for_the_one_of_a_person_beside_what_their_profile_left() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let theirs =
        "powershell -NoProfile -Command \"Write-Host -NoNewline Mine; Start-Sleep 12; Write-Host ('E' + 'nd')\"\r";
    let leaves = Kind::Terminal { shell: Some(LEAVES.into()) };

    // They were first.
    let mut nova = Asks::open(folder.path(), &mut w, leaves.clone()).await;
    let mut pane = Pane::open(folder.path(), nova.1);
    pane.until("the prompt", |p| p.screen().ends_with('>')).await;
    pane.write(theirs);
    pane.until("theirs runs", |p| p.screen().ends_with("\nMine")).await;
    let id = Uuid::now_v7();
    nova.runs(id, "echo of-nova");
    nova.until(id, Does::Theirs).await;
    pane.until("its end", |p| p.screen().contains("\nMineEnd\n")).await;
    assert!(!pane.screen().contains("of-nova"), "{}", pane.screen());

    // Theirs came while the first one of Nova waited for the prompt.
    let mut nova = Asks::open(folder.path(), &mut w, leaves).await;
    let mut pane = Pane::open(folder.path(), nova.1);
    pane.until("the prompt", |p| p.screen().ends_with('>')).await;
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    nova.runs(one, "echo One");
    // They have a line each to the engine, and what comes first there was first.
    nova.until(one, Does::Goes).await;
    pane.write(theirs);
    nova.runs(two, "echo Two");
    nova.until(two, Does::Over).await;
    pane.sees("\nTwo\n").await;
    let screen = pane.screen();
    let at = |what: &str| screen.find(what).unwrap_or_else(|| panic!("no {what:?} in {screen}"));
    assert!(at("\nOne\n") < at("\nMineEnd\n") && at("\nMineEnd\n") < at("\nTwo\n"), "{screen}");
}

#[tokio::test]
#[cfg(unix)]
async fn a_command_of_nova_says_that_it_asks_and_goes_on_with_the_answer() {
    let (folder, _host, mut w, _pane) = desk().await;
    let mut nova = Asks::open(folder.path(), &mut w, sh()).await;
    for asks in ["read it", "/bin/sh -c 'read it'"] {
        let id = Uuid::now_v7();
        nova.runs(id, &format!("printf 'Add it? [y/N] '; {asks}; echo Done"));
        let said = nova.until(id, Does::Asks).await;
        assert_eq!(said.last().map(String::as_str), Some("Add it? [y/N]"), "{asks}");
        let mut pane = Pane::open(folder.path(), nova.1);
        pane.sees("[y/N]").await;
        pane.write("y\r");
        let said = nova.until(id, Does::Over).await;
        assert_eq!(said.last().map(String::as_str), Some("Done"), "the answer to a command is no command: {asks}");
    }
}

/// The sign-in of a maker that asks for a key and shows it as it is typed, as most do.
pub(crate) fn signs_in(folder: &Path) -> String {
    let (name, by, asks) = if cfg!(windows) {
        ("maker.cmd", "cmd /d /c", "@set /p key=Paste your key: \r\n@echo Thanks\r\n")
    } else {
        ("maker", "/bin/sh", "printf 'Paste your key: '; read key; echo Thanks\n")
    };
    let maker = folder.join(name);
    std::fs::write(&maker, asks).unwrap();
    format!("{by} {} login", maker.display())
}

/// The key is on the screen of the one who signs in, and in no file: neither of a shell where Nova typed the command, nor of a
/// terminal that is the sign-in itself.
#[tokio::test]
async fn what_is_typed_into_a_sign_in_is_never_written_down() {
    const KEY: &str = "sk-of-nobody-0123456789";
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let signs = signs_in(folder.path());
    for itself in [false, true] {
        let shell = if itself { Kind::Terminal { shell: Some(signs.clone()) } } else { sh() };
        let nova = Asks::open(folder.path(), &mut w, shell).await;
        let mut pane = Pane::open(folder.path(), nova.1);
        if !itself {
            nova.runs(Uuid::now_v7(), &signs);
        }
        pane.sees("Paste your key:").await;
        pane.write(&format!("{KEY}\r"));
        pane.sees("Thanks").await;
        assert!(pane.screen().contains(KEY), "{}", pane.screen());
        if !itself {
            pane.write("exit\r");
        }
        let file = folder.path().join("terminals").join(format!("{}.json", nova.1));
        let kept = loop {
            let kept = std::fs::read_to_string(&file).unwrap_or_default();
            if kept.contains("The shell has ended") {
                break kept;
            }
            pane.wait(20).await;
        };
        assert!(!kept.contains(KEY), "itself: {itself}, {kept}");
    }
}

/// What a failed installer said is shown to the person, and its last line is not where the shell is.
#[tokio::test]
#[cfg(unix)]
async fn a_prompt_of_several_lines_is_nothing_that_a_command_said() {
    let (folder, _host, mut w, _pane) = desk().await;
    let mut nova = Asks::open(folder.path(), &mut w, sh()).await;
    let id = Uuid::now_v7();
    nova.runs(id, "PS1=$(printf '\\nsomebody in a folder\\n> ')");
    nova.until(id, Does::Over).await;
    for _ in 0..2 {
        let id = Uuid::now_v7();
        nova.runs(id, "echo Done");
        assert_eq!(nova.until(id, Does::Over).await, ["Done"]);
    }
}

/// Half a line of theirs stood at the prompt, and a sign-in was typed behind it.
#[tokio::test]
#[cfg(unix)]
async fn a_command_of_nova_is_never_mixed_with_what_a_person_types() {
    let (folder, _host, mut w, mut pane) = desk().await;
    let mut nova = Asks::open(folder.path(), &mut w, sh()).await;
    nova.1 = pane.thing;
    pane.write("echo half ");
    pane.sees("> echo half").await;
    let id = Uuid::now_v7();
    nova.runs(id, "echo of nova");
    nova.until(id, Does::Theirs).await;
    pane.write("a line\r");
    pane.sees("\nhalf a line\n").await;
    pane.wait(500).await;
    assert!(!pane.screen().contains("of nova"), "{}", pane.screen());

    // Whoever waits behind a command that the person was quicker than hears it too: the profile has started a program.
    let asks = "/bin/sh -c 'echo Begins; set -m; /bin/cat; exec /bin/sh'";
    let thing = w.make(Kind::Terminal { shell: Some(asks.into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.sees("Begins").await;
    nova.1 = thing;
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    nova.runs(one, "echo one");
    nova.until(one, Does::Asks).await;
    nova.runs(two, "echo two");
    nova.until(two, Does::Goes).await;
    pane.write("mine\r");
    nova.until(one, Does::Theirs).await;
    nova.until(two, Does::Theirs).await;

    // What they type before the shell is there comes behind the command and not into it.
    let thing = w.make(Kind::Terminal { shell: Some("/bin/sh -c 'sleep 1; exec /bin/sh'".into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.until("the terminal", |p| p.copy.now.is_some()).await;
    nova.1 = thing;
    let id = Uuid::now_v7();
    nova.runs(id, "echo of nova");
    nova.until(id, Does::Goes).await;
    pane.write("echo of mine\r");
    pane.sees("\nof mine\n").await;
    let screen = pane.screen();
    assert!(screen.find("\nof nova\n").unwrap() < screen.find("\nof mine\n").unwrap(), "{screen}");
}

/// A window says it again after each break. An installer must not begin a second time because of that.
#[tokio::test]
#[cfg(unix)]
async fn a_command_of_nova_runs_once_however_often_it_is_said() {
    let (folder, mut host, mut w, _pane) = desk().await;
    let mut nova = Asks::open(folder.path(), &mut w, sh()).await;
    let file = folder.path().join("runs");
    let (id, command) = (Uuid::now_v7(), format!("echo once >> '{}'", file.display()));
    nova.runs(id, &command);
    nova.runs(id, &command);
    nova.until(id, Does::Over).await;
    host.kill_and_start();
    let raw = Raw::open(folder.path()).await;
    raw.say(&Up::Watch { since: None });
    let mut nova = Asks(raw, nova.1);
    nova.runs(id, &command);
    nova.until(id, Does::Over).await;
    let next = Uuid::now_v7();
    nova.runs(next, "echo Next");
    nova.until(next, Does::Over).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "once\n");
}

/// The person is somewhere else and copies there: nothing of a program that they do not see takes the place of that.
#[tokio::test]
#[cfg(unix)]
async fn a_program_that_nobody_sees_puts_nothing_into_the_clipboard() {
    let (_folder, _host, _w, mut pane) = desk().await;
    // It is printed by what it stands for, so the word at its end is not in the line that was typed.
    let copies = |word: &str, base64: &str| format!("printf '\\033]52;c;{base64}\\007'; echo {word} $((40 + 2))\r");
    pane.write(&copies("one", "b25l"));
    pane.sees("one 42").await;
    pane.until("the clipboard", |p| p.copied == ["one"]).await;
    pane.write(&format!("sleep 1; {}", copies("two", "dHdv")));
    let away = pane.copy.resize(SIZE, false);
    pane.say(away);
    pane.sees("two 42").await;
    let back = pane.copy.resize(SIZE, true);
    pane.say(back);
    pane.write(&copies("six", "c2l4"));
    pane.sees("six 42").await;
    pane.until("the clipboard", |p| p.copied.last().is_some_and(|it| it == "six")).await;
    assert_eq!(pane.copied, ["one", "six"]);
}

/// Every program can say where it is, also on another computer. That folder is there, so only its name can be the reason.
#[tokio::test]
#[cfg(unix)]
async fn a_shell_does_not_come_back_on_another_computer() {
    let (folder, mut host, _w, mut pane) = desk().await;
    let apart = tempfile::tempdir().unwrap();
    let place = nova_model::files::real(apart.path()).unwrap();
    pane.write("echo was $((40 + 2))\r");
    pane.until("the next line to type in", |p| p.screen().contains("\nwas 42") && p.screen().ends_with('>')).await;
    makes_room(folder.path(), &mut host).await;
    let file = std::fs::read_dir(folder.path().join("terminals")).unwrap().next().unwrap().unwrap().path();
    let mut kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let far = if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{}", place.display()) };
    kept["folder"] = far.into();
    std::fs::write(&file, kept.to_string()).unwrap();
    host.start_again();
    pane.until("a new shell", |p| p.screen().trim_end().ends_with(['$', '#', '%'])).await;
    pane.write("pwd; echo new $((1 + 1))\r");
    pane.sees("\nnew 2").await;
    let screen = pane.screen();
    assert!(!screen.contains(&format!("\n{}", place.display())) && !screen.contains("\n//"), "{screen}");
}

#[tokio::test]
#[cfg(unix)]
async fn a_shell_that_ends_says_so_and_nobody_starts_two() {
    let (folder, _host, _w, mut pane) = desk().await;
    let mut other = Pane::open(folder.path(), pane.thing);
    other.sees(">").await;
    pane.write("exit 3\r");
    let ended = |p: &Pane| p.copy.now.as_ref().and_then(|now| now.ended.clone());
    pane.until("its end", |p| ended(p).is_some()).await;
    other.until("its end", |p| ended(p).is_some()).await;
    assert!(ended(&pane).unwrap().contains('3'), "{:?}", ended(&pane));
    // Both press Enter, one of them a little late.
    let late = other.copy.again();
    pane.say(pane.copy.again());
    let run = |p: &Pane| p.copy.now.as_ref().unwrap().run;
    pane.until("a new one", |p| ended(p).is_none()).await;
    let new = run(&pane);
    other.say(late);
    other.until("the same", |p| ended(p).is_none()).await;
    pane.wait(300).await;
    other.wait(300).await;
    assert_eq!([run(&pane), run(&other)], [new; 2]);
}

#[tokio::test]
#[cfg(unix)]
async fn two_windows_see_the_same_and_the_one_in_use_gives_the_size() {
    let (folder, _host, _w, mut one) = desk().await;
    let large = Size { cols: 120, rows: 40 };
    let mut two = Pane::by(Local::of(folder.path()).unwrap(), one.thing, large);
    two.until("its size", |p| p.copy.now.as_ref().is_some_and(|now| now.size == large)).await;
    two.write("stty size\r");
    // Each with the prompt behind it: what is typed before the prompt comes stands in front of it, and the answer after it.
    two.sees("\n40 120\n>").await;
    one.sees("\n40 120\n>").await;
    one.write("stty size\r");
    one.sees("\n24 80\n>").await;
    two.sees("\n24 80\n>").await;
    two.write("echo from two\r");
    one.sees("\nfrom two\n>").await;
    one.wait(100).await;
    two.wait(100).await;
    assert_eq!(one.screen(), two.screen());
    drop(two);
    one.until("the size of the one that is left", |p| p.copy.now.as_ref().is_some_and(|now| now.size == SIZE)).await;
}

/// A window that loses the keyboard says so to a program that wants to know, as the console of Windows always does. Nobody
/// typed there, so the size stays that of the other one.
#[tokio::test]
#[cfg(unix)]
async fn a_window_that_only_says_it_lost_the_keyboard_does_not_take_the_size() {
    let (folder, _host, _w, mut one) = desk().await;
    let large = Size { cols: 120, rows: 40 };
    let mut two = Pane::by(Local::of(folder.path()).unwrap(), one.thing, large);
    two.until("its size", |p| p.copy.now.as_ref().is_some_and(|now| now.size == large)).await;
    for says in ["\x1b[O", "\x1b[I"] {
        one.write(says);
        one.wait(300).await;
        two.wait(100).await;
        assert_eq!(two.copy.now.as_ref().unwrap().size, large, "{says:?}");
    }
    one.write("\x15stty size\r");
    one.sees("\n24 80").await;
}

/// The shell has the size of the window in which one types before it has the words. Else it draws its line once more in
/// the middle of the answer, and the answer is for the other size.
#[tokio::test]
#[cfg(unix)]
async fn a_command_typed_in_the_other_window_finds_the_size_of_that_window() {
    let (folder, _host, _w, mut one) = desk().await;
    let mut two = Pane::by(Local::of(folder.path()).unwrap(), one.thing, Size { cols: 120, rows: 40 });
    two.until("the prompt", |p| p.screen().ends_with('>')).await;
    for _ in 0..200 {
        for (pane, size) in [(&mut one, "24 80"), (&mut two, "40 120")] {
            pane.write("stty size\r");
            pane.until(size, |p| p.screen().ends_with(&format!("\n{size}\n>"))).await;
        }
    }
}

/// A line broke before the window heard what of its words arrived. The next one says that before anything else, so the
/// window goes on from there instead of from the beginning.
#[tokio::test]
async fn a_line_that_comes_back_first_says_how_much_was_typed() {
    let (folder, _host, _w, pane) = desk().await;
    let (thing, pen) = (pane.thing, uuid::Uuid::now_v7());
    let run = pane.copy.now.as_ref().unwrap().run;
    let up = |up| Up::Terminal { thing, up };
    let mut first = Raw::open(folder.path()).await;
    first.say(&up(TerminalUp::Type { pen, run, at: 0, bytes: b"echo".to_vec() }));
    // It arrived. What is said about it goes nowhere.
    while !matches!(first.hear().await, Down::Terminal { down: TerminalDown::Typed { at: 4, .. }, .. }) {}
    drop(first);
    let mut next = Raw::open(folder.path()).await;
    next.say(&up(TerminalUp::Open { size: SIZE, front: true, pen: Some(pen) }));
    let Down::Terminal { down, .. } = next.hear().await else { panic!("something else came first") };
    assert!(matches!(down, TerminalDown::Typed { run: of, at: 4 } if of == run), "{down:?}");
    let Down::Terminal { down, .. } = next.hear().await else { panic!("no screen came") };
    assert!(matches!(down, TerminalDown::Frame(_)), "{down:?}");
}

/// A window that hears nothing, another that hears all, and Ctrl+C in the middle of it.
#[tokio::test(flavor = "multi_thread")]
#[cfg(unix)]
async fn a_flood_fills_nothing_and_does_not_hold_up_the_keyboard() {
    let (folder, host, _w, mut pane) = desk().await;
    let mut deaf = Raw::open(folder.path()).await;
    deaf.say(&Up::Terminal { thing: pane.thing, up: TerminalUp::Open { size: SIZE, front: false, pen: None } });
    let before = pane::used(host.pid()).0;
    let mut slowest = std::time::Duration::ZERO;
    for round in 0..10 {
        pane.write("yes 'a line of a program that never stops'\r");
        pane.sees("stops\na line of").await;
        pane.wait(300).await;
        let began = Instant::now();
        pane.write("\u{3}");
        pane.until("the prompt", |p| p.screen().lines().last() == Some(">")).await;
        slowest = slowest.max(began.elapsed());
        pane.write(&format!("clear; echo round {round}\r"));
        pane.sees(&format!("round {round}\n")).await;
    }
    let after = pane::used(host.pid()).0;
    println!("Ctrl+C in a flood: slowest of 10 {slowest:?}; memory {before} MB before, {after} MB after");
    assert!(slowest < std::time::Duration::from_millis(if cfg!(debug_assertions) { 400 } else { 100 }), "{slowest:?}");
    let mut frames = 0;
    while let Ok(Down::Terminal { .. }) = tokio::time::timeout(std::time::Duration::from_millis(200), deaf.hear()).await
    {
        frames += 1;
    }
    assert!(frames <= 4, "a window that says nothing got {frames} frames");
    // 100,000 rows of history and no more.
    assert!(after < before + 150, "{before} MB before, {after} MB after");
}

/// The emulator kept a thousand empty rows, 5 MB, from the first row on that did not fit any more. And each row that it wrote
/// had memory of its own: 60,000 rows of a build were 18 MB more, for as long as the terminal was open.
#[tokio::test]
#[cfg(target_os = "macos")]
async fn what_a_terminal_wrote_is_small_once_nothing_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    // As the window starts it: only so the system takes back at once what a program does not need.
    let mut program = std::process::Command::new(env!("CARGO_BIN_EXE_nova-host"));
    nova_first::lean(program.env("SHELL", "/bin/sh"));
    let host = Engine::launch(program, folder.path(), &["--pretend"]);
    let mut window = Window::open(folder.path());
    let thing = window.make(sh()).await;
    let mut pane = Pane::by(Local::of(folder.path()).unwrap(), thing, Size { cols: 200, rows: 40 });
    pane.sees("$").await;
    // As the system counts it, in megabytes.
    let holds = || {
        // SAFETY: only numbers, and the system writes no more of them than there is room for.
        let (done, takes) = unsafe {
            let mut takes: libc::rusage_info_v2 = std::mem::zeroed();
            (libc::proc_pid_rusage(host.pid() as i32, libc::RUSAGE_INFO_V2, (&raw mut takes).cast()), takes)
        };
        assert_eq!(done, 0);
        takes.ri_phys_footprint as f64 / f64::from(1 << 20)
    };
    let before = holds();
    let line = r#"print "   Compiling part-" i " v0.1.0 (/somewhere/crates/part-" i ")""#;
    let mut more = vec![];
    for (rows, most) in [(60, 1.5), (60_000, 3.0)] {
        pane.write(&format!("awk 'BEGIN {{for (i=1; i<={rows}; i++) {line}; print \"wrote \" {rows}}}'\r"));
        pane.sees(&format!("wrote {rows}")).await;
        let until = Instant::now() + LONG_ENOUGH;
        while holds() > before + most && Instant::now() < until {
            pane.wait(100).await;
        }
        more.push(holds() - before);
    }
    println!("{before:.1} MB before, {more:.1?} more with 60 rows and with 60,000");
    assert!(more[0] <= 1.5 && more[1] <= 3.0, "{more:.1?} MB more with 60 rows and with 60,000");
}

/// What tests type is no history of the person whose computer it is: theirs keeps only the last 500 lines.
#[tokio::test]
#[cfg(unix)]
async fn a_shell_of_a_test_writes_no_history() {
    let (_folder, _host, _w, mut pane) = desk().await;
    pane.write("echo \"<${HISTFILE-as always}>\"\r");
    pane.sees("\n<>").await;
}

/// A program that asks and never listens to the answers.
#[tokio::test]
#[cfg(unix)]
async fn questions_without_end_harm_nobody() {
    let (_folder, host, _w, mut pane) = desk().await;
    pane.write("stty -echo; i=0; while [ $i -lt 20000 ]; do printf '\\033[6n\\033[c'; i=$((i+1)); done; echo asked\r");
    pane.sees("asked").await;
    assert!(pane::used(host.pid()).0 < 200);
}

#[tokio::test]
#[cfg(unix)]
async fn a_hundred_thousand_rows_can_be_read_back_from_the_shell() {
    let (_folder, _host, _w, mut pane) = desk().await;
    let last = 100_000 + u64::from(SIZE.rows) - 1;
    pane.write(&format!("awk 'BEGIN {{for (i=1; i<={last}; i++) print i}}'\r"));
    pane.sees(&format!("\n{last}\n>")).await;
    let frame = pane.copy.now.as_ref().unwrap();
    let (first, top) = (frame.first, frame.top);
    assert_eq!(top - first, 100_000);
    for n in first..top {
        if pane.copy.row(n).is_none() {
            let request = pane.copy.want(n..top);
            pane.say(request);
            pane.until("a row of history", |p| p.copy.row(n).is_some()).await;
        }
        assert_eq!(pane.copy.row(n).unwrap().row.text.as_ref(), (n - first + 1).to_string());
    }
}

/// What a person who scrolls sees is what the program wrote, also from far back.
#[tokio::test]
#[cfg(unix)]
async fn history_comes_when_it_is_asked_for_and_a_line_is_found_again_at_another_width() {
    let (_folder, _host, _w, mut pane) = desk().await;
    let long = "w".repeat(150);
    pane.write(&format!("i=0; while [ $i -lt 3000 ]; do i=$((i+1)); echo row $i {long}; done\r"));
    pane.sees("row 3000 ").await;
    let first = |p: &Pane| p.copy.now.as_ref().unwrap().first;
    let up = pane.copy.want(first(&pane)..first(&pane) + 10);
    pane.say(up);
    let begins = |p: &Pane, words: &str| {
        let from = first(p);
        (from..from + 400).find(|n| p.copy.row(*n).is_some_and(|r| r.row.text.starts_with(words)))
    };
    pane.until("the start", |p| begins(p, "row 20 ").is_some()).await;
    let row = pane.copy.row(begins(&pane, "row 20 ").unwrap()).unwrap().clone();
    assert!(row.row.wraps);
    let small = pane.copy.resize(Size { cols: 40, rows: 24 }, true);
    pane.say(small);
    pane.until("the width", |p| p.copy.now.as_ref().is_some_and(|now| now.size.cols == 40)).await;
    let ask = pane.copy.land(row.line, 0);
    pane.say([ask]);
    pane.until("the line", |p| p.copy.landed.is_some()).await;
    let (_, n) = pane.copy.landed.take().unwrap();
    assert!(pane.copy.row(n).unwrap().row.text.starts_with("row 20 "), "{:?}", pane.copy.row(n));
}

/// The three that people have there: each answers, knows its size, stops at Ctrl+C in a flood, and ends.
#[tokio::test(flavor = "multi_thread")]
#[cfg(windows)]
async fn each_shell_of_windows_answers_resizes_stops_and_ends() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let width = "powershell -NoProfile -Command [Console]::WindowWidth";
    for (shell, add, answer, width, flood) in [
        ("cmd.exe", "set /a 6*7", "42", width, "for /L %i in (1,0,2) do @echo a flood"),
        ("powershell.exe", "6*7", "42", "[Console]::WindowWidth", "while (1) { 'a flood' }"),
        (GIT, "echo $((6*7))", "42", "stty size | cut -d' ' -f2", "yes 'a flood'"),
    ] {
        let thing = window.make(Kind::Terminal { shell: Some(shell.into()) }).await;
        let mut pane = Pane::open(folder.path(), thing);
        pane.until("a prompt", |p| p.screen().ends_with(['>', '$'])).await;
        let line = |p: &Pane, words: &str| p.screen().lines().any(|l| l.trim_end().starts_with(words));
        pane.write(&format!("{add}\r"));
        pane.until("the answer", |p| line(p, answer)).await;
        let wide = pane.copy.resize(Size { cols: 101, rows: 30 }, true);
        pane.say(wide);
        pane.wait(300).await;
        pane.write(&format!("{width}\r"));
        pane.until("the width", |p| line(p, "101")).await;
        pane.write(&format!("{flood}\r"));
        pane.sees("a flood\na flood\na flood\n").await;
        pane.wait(500).await;
        let began = Instant::now();
        pane.write("\u{3}");
        pane.until("the prompt", |p| p.screen().ends_with(['>', '$'])).await;
        println!("{shell}: Ctrl+C in a flood took {:?}", began.elapsed());
        pane.wait(200).await;
        pane.write("exit\r");
        pane.until("its end", |p| p.copy.now.as_ref().is_some_and(|now| now.ended.is_some())).await;
        let again = pane.copy.again();
        pane.say(again);
        pane.until("a new one", |p| p.copy.now.as_ref().is_some_and(|now| now.ended.is_none())).await;
        pane.until("its prompt", |p| p.screen().ends_with(['>', '$'])).await;
    }
}

/// The engine ends the hard way, and the shells with everything in them go too. A program ran in this one.
#[tokio::test]
#[cfg(windows)]
async fn a_killed_engine_leaves_no_shell_and_keeps_the_screen() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.make(Kind::Terminal { shell: Some("powershell.exe".into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.until("a prompt", |p| p.screen().ends_with('>')).await;
    pane.write("\"pid $PID kept\"; ping -n 300 127.0.0.1 | Out-Null\r");
    pane.sees("\npid ").await;
    let screen = pane.screen();
    let pid = screen.split("\npid ").nth(1).unwrap().split(' ').next().unwrap().to_owned();
    // Nova writes it five seconds after the start at the soonest. By then the shell is out of the engine's job, too.
    let file = folder.path().join("terminals").join(format!("{thing}.json"));
    let words = format!("pid {pid} kept");
    let until = Instant::now() + LONG_ENOUGH;
    while !std::fs::read_to_string(&file).is_ok_and(|it| it.contains(&words) && it.contains("\"busy\":true")) {
        assert!(Instant::now() < until, "never written\n{}", pane.screen());
        pane.wait(50).await;
    }
    host.kill_and_start();
    pane.until("the words of its end", |p| p.copy.now.as_ref().is_some_and(|now| now.ended.is_some())).await;
    assert!(pane.screen().contains(&words), "{}", pane.screen());
    let list = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
    assert!(!String::from_utf8_lossy(&list.stdout).contains(&pid), "the old shell has gone too");
}

/// Since 25 December one in which nothing ran does not say that it ended: a new one goes on under its words.
#[tokio::test]
#[cfg(windows)]
async fn a_shell_that_waited_comes_back_by_itself_with_its_words_above_on_windows() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.make(Kind::Terminal { shell: Some("powershell.exe".into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.until("a prompt", |p| p.screen().ends_with('>')).await;
    pane.write("\"was $(40 + 2)\"\r");
    pane.until("the next line to type in", |p| p.screen().contains("\nwas 42") && p.screen().ends_with('>')).await;
    let run = pane.copy.now.as_ref().unwrap().run;
    makes_room(folder.path(), &mut host).await;
    host.start_again();
    pane.until("a new shell", |p| {
        p.copy.now.as_ref().is_some_and(|now| now.run != run && now.ended.is_none()) && p.screen().ends_with('>')
    })
    .await;
    pane.write("\"new $(1 + 1)\"\r");
    pane.sees("\nnew 2").await;
    let all = all_rows(&mut pane).await;
    assert!(all.clone().any(|n| &*pane.copy.row(n).unwrap().row.text == "was 42"), "{}", pane.screen());
}

/// A request in flight also makes want() return None. Wait for the rows themselves.
#[cfg(windows)]
async fn all_rows(pane: &mut Pane) -> std::ops::Range<u64> {
    tokio::time::timeout(LONG_ENOUGH, async {
        loop {
            let now = pane.copy.now.as_ref().unwrap();
            let all = now.first..now.top + u64::from(now.size.rows);
            if all.clone().all(|n| pane.copy.row(n).is_some()) {
                return all;
            }
            let request = pane.copy.want(all);
            pane.say(request);
            let down = pane.down.recv().await.expect("a reply with history");
            pane.take(down);
        }
    })
    .await
    .expect("every row of history")
}

/// Windows wraps by itself and paints its screen again after each new size. No row may be there twice, or be gone.
#[tokio::test]
#[cfg(windows)]
async fn another_width_doubles_no_row_on_windows() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.make(Kind::Terminal { shell: Some("powershell.exe -NoProfile".into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.until("a prompt", |p| p.screen().ends_with('>')).await;
    pane.write("1..60 | % { \"number $_ of rows that are long enough for two at forty columns\" }\r");
    pane.sees("number 60 of").await;
    pane.until("the prompt after all sixty rows", |p| p.screen().ends_with('>')).await;
    for (cols, rows) in [(40, 24), (120, 24), (120, 40), (80, 12), (80, 24)] {
        let size = pane.copy.resize(Size { cols, rows }, true);
        pane.say(size);
        pane.until("the prompt at the new size", |p| {
            p.copy.now.as_ref().is_some_and(|now| now.size == Size { cols, rows }) && p.screen().ends_with('>')
        })
        .await;
        let text: String =
            all_rows(&mut pane).await.map(|n| format!("{}\n", pane.copy.row(n).unwrap().row.text)).collect();
        for i in 1..=60 {
            let count = text.matches(&format!("number {i} of")).count();
            assert_eq!(count, 1, "at {cols} by {rows} number {i} is there {count} times:\n{text}");
        }
    }
}

/// A window dragged while something prints. Before, each new size cost a row or two, and had others twice.
/// A line can still be missing on a computer at its limit: Windows drops some itself when it is far behind.
#[tokio::test]
#[cfg(windows)]
async fn a_window_dragged_in_a_flood_has_every_line_once_on_windows() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.make(Kind::Terminal { shell: Some("powershell.exe -NoProfile".into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.until("a prompt", |p| p.screen().ends_with('>')).await;
    pane.write("1..400 | % { \"number $_ of rows that are long enough for two at forty columns\"; if ($_ % 5 -eq 0) { sleep -m 5 } }; 'the ' + 'end'\r");
    pane.sees("number 5 of").await;
    let mut sizes = 0;
    while !pane.screen().contains("the end") {
        let (cols, rows) = (30 + sizes * 37 % 90, 10 + sizes * 11 % 30);
        let size = pane.copy.resize(Size { cols, rows }, true);
        pane.say(size);
        pane.wait(40 + u64::from(sizes * 29 % 80)).await;
        sizes += 1;
    }
    pane.until("the prompt after the flood", |p| p.screen().ends_with('>')).await;
    let text = all_rows(&mut pane)
        .await
        .map(|n| pane.copy.row(n).unwrap())
        .fold(String::new(), |text, r| text + &r.row.text + if r.row.wraps { "" } else { "\n" });
    let count =
        |i: &i32| text.matches(&format!("number {i} of rows that are long enough for two at forty columns")).count();
    let wrong: Vec<_> = (1..=400).filter(|i| count(i) != 1).map(|i| (i, count(&i))).collect();
    assert!(sizes > 10 && wrong.is_empty(), "after {sizes} sizes, line and how often: {wrong:?}");
}
