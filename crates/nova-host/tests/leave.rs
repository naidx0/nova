//! The engine makes room for another version: when nothing runs, or at once when the person says so. Nothing is cut off
//! that they were not told of, and nothing is lost either way.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::*;
use nova_link::{Ear, Line, Local, Out, Road};
use nova_model::{
    terminal::{Size, TerminalUp},
    *,
};
use std::{path::Path, time::Duration};
use tokio::time::{sleep, timeout};

/// What a window of another version says to the engine.
pub(super) struct Asks {
    ear: Ear,
    line: Line,
}

impl Asks {
    pub(super) async fn of(folder: &Path, program: &Path) -> Self {
        let (ear, line, send) = nova_link::open(Local::of(folder).unwrap().dial().await.unwrap());
        tokio::spawn(send);
        let it = Self { ear, line };
        it.say(program, false);
        it
    }

    /// Any other program will do: it is only compared.
    async fn other(folder: &Path) -> Self {
        Self::of(folder, &std::env::current_exe().unwrap()).await
    }

    pub(super) fn say(&self, program: &Path, now: bool) {
        self.line.send(
            Out::words(&MakeRoom { program: program.display().to_string(), now, idle: false, stops: false }).unwrap(),
        );
    }

    #[cfg(unix)]
    fn idle(&self) {
        let request = serde_json::json!({"room": std::env::current_exe().unwrap(), "now": false, "idle": true});
        self.line.send(Out::words(&request).unwrap());
    }

    pub(super) async fn hears(&mut self) -> Stays {
        timeout(LONG_ENOUGH, self.ear.next()).await.expect("no answer").expect("the engine is gone")
    }

    pub(super) async fn until(&mut self, what: Stays) {
        while self.hears().await != what {}
    }
}

async fn desk() -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.thread().await;
    (folder, host, window, thing)
}

/// The next version starts, and the window has caught up with it.
async fn next(host: &mut Engine, w: &mut Window) {
    let starts = w.starts.len();
    assert!(host.over().success(), "it did not end by itself");
    host.start_again();
    w.until("the next engine", |w| w.starts.len() > starts).await;
    let _ = w.act(Act::Stop { thing: ThingId::new() }).await;
}

#[tokio::test]
async fn at_rest_it_goes_at_once_and_the_talk_goes_on_in_the_next() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say hello").await;
    w.ended(thing, 1).await;
    // The agent's program is still there and ready for more. That alone is no reason to stay.
    let mut asks = Asks::other(folder.path()).await;
    asks.until(Stays::Leaves).await;
    next(&mut host, &mut w).await;
    w.say(thing, "say here again").await;
    w.ended(thing, 2).await;
    assert_eq!((w.words(thing), w.ends(thing)), (vec!["hello", "here again"], vec![Why::Done, Why::Done]));
    assert!(w.notes(thing).is_empty(), "{:?}", w.notes(thing));
}

/// An older one that comes after it has nothing to put into the index at its start.
#[tokio::test]
async fn all_that_was_said_is_in_the_index_before_it_goes() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say hello").await;
    w.ended(thing, 1).await;
    assert_eq!(wait_for_the_index(folder.path()), 2);
    Asks::other(folder.path()).await.until(Stays::Leaves).await;
    assert!(host.over().success(), "it did not end by itself");
    assert_eq!(wait_for_the_index(folder.path()), 0);
}

/// `nova stop` on a server is the very program that runs, and no other version follows. Whoever looks from another
/// computer hears that it was stopped.
#[tokio::test]
async fn one_that_is_stopped_goes_at_once_whatever_runs_and_says_so() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say one\nsleep 60000").await;
    w.until("the first word", |w| w.words(thing) == ["one"]).await;
    let (mut ear, line, send) = nova_link::open(Local::of(folder.path()).unwrap().dial().await.unwrap());
    tokio::spawn(send);
    line.send(Out::words(&Up::Hello { protocol: PROTOCOL, window: "another".into() }).unwrap());
    assert!(matches!(ear.next().await.unwrap(), Down::Welcome { .. }));
    let stop = serde_json::json!({"room": "", "now": true, "stops": true});
    let (mut own, line, send) = nova_link::open(Local::of(folder.path()).unwrap().dial().await.unwrap());
    tokio::spawn(send);
    line.send(Out::words(&stop).unwrap());
    assert_eq!(timeout(LONG_ENOUGH, own.next::<Stays>()).await.unwrap().unwrap(), Stays::Leaves);
    let words = loop {
        if let Down::Bye { words } = ear.next().await.unwrap() {
            break words;
        }
    };
    assert_eq!(words, "Nova was stopped on this computer. Start it again to go on.");
    next(&mut host, &mut w).await;
    assert_eq!(w.words(thing), ["one"]);
    assert_eq!(times_told(folder.path(), "say one"), 1);
}

#[tokio::test]
async fn it_waits_for_the_turn_and_for_what_waits_behind_it() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "say one\nsleep 1200\nsay two").await;
    w.until("the first word", |w| w.words(thing) == ["one"]).await;
    let second = w.say(thing, "sleep 600\nsay three").await;
    let mut asks = Asks::other(folder.path()).await;
    assert_eq!(asks.hears().await, Stays::Until { threads: 1, terminals: 0 });
    asks.until(Stays::Leaves).await;
    next(&mut host, &mut w).await;
    assert_eq!((w.words(thing), w.sent(second)), (vec!["one", "two", "three"], Some(Sent::Taken)));
    assert_eq!(w.ends(thing), [Why::Done, Why::Done]);
    assert_eq!((times_told(folder.path(), "say one"), times_told(folder.path(), "sleep 600")), (1, 1));
}

/// What was said while it worked and came too late for that turn has its own, though a newer version waits for the end.
#[tokio::test]
async fn words_that_missed_the_turn_are_answered_before_it_goes() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "misses\nsay one\nsleep 1000\nsay two").await;
    w.until("the first word", |w| w.words(thing) == ["one"]).await;
    let (second, act) = say_now(thing, "say three");
    w.ok(act).await;
    let mut asks = Asks::other(folder.path()).await;
    asks.until(Stays::Leaves).await;
    next(&mut host, &mut w).await;
    assert_eq!((w.words(thing), w.sent(second)), (vec!["one", "two", "three"], Some(Sent::Taken)));
    assert_eq!(w.ends(thing), [Why::Done, Why::Done]);
}

#[tokio::test]
async fn replace_before_end() {
    replace_at(0).await;
}

#[tokio::test]
async fn replace_after_end() {
    replace_at(1).await;
}

#[tokio::test]
async fn replace_after_acceptance() {
    replace_at(2).await;
}

#[tokio::test]
async fn replace_after_begin() {
    replace_at(3).await;
}

async fn replace_at(at: usize) {
    use desk::puppet::{Here, Puppet, pick_of};
    use nova_agents::{Event, Tell};

    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "first").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    p.words("first", "one").await;
    w.until("first words", |w| w.words(thing) == ["one"]).await;
    let (second, act) = say_now(thing, "Behind it");
    w.ok(act).await;
    assert!(matches!(p.hear().await, Tell::Steer { .. }));
    let mut asks = None;
    for step in 0..4 {
        if step == at {
            let mut new = Asks::of(folder.path(), Path::new(env!("CARGO_BIN_EXE_nova-host"))).await;
            assert_eq!(new.hears().await, Stays::Until { threads: 1, terminals: 0 }, "at {at}");
            asks = Some(new);
        }
        match step {
            0 => {
                p.end(key.clone(), Why::Done).await;
                w.ended(thing, 1).await;
            }
            1 => {
                p.tell(Event::Steered { key: second.to_string(), taken: true }).await;
                w.until("accepted", |w| w.sent(second) == Some(Sent::Taken)).await;
            }
            2 => {
                assert!(timeout(Duration::from_millis(200), p.events.closed()).await.is_err(), "lost at {at}");
                p.tell(Event::Began(None)).await;
                w.until("another turn", |w| w.busy(thing)).await;
            }
            _ => p.words("second", "two").await,
        }
    }
    p.tell(Event::Ended(None, Why::Done)).await;
    asks.unwrap().until(Stays::Leaves).await;
    drop(host);
    let mut reopened = Window::open(folder.path());
    let _new = Here::start(folder.path(), &[&a]);
    // A new window gets history only for the threads it opens.
    reopened.look_at(thing).await;
    reopened.until("both turns", |w| w.ends(thing).len() == 2).await;
    assert_eq!(reopened.words(thing), ["one", "two"]);
    assert_eq!(reopened.ends(thing), [Why::Done, Why::Done]);
    assert_eq!(reopened.sent(second), Some(Sent::Taken));
}

#[tokio::test]
async fn a_missing_receipt_does_not_delay_every_later_turn() {
    let (folder, mut host, mut w, thing) = desk().await;
    w.say(thing, "misses\nno-receipt\nsay one\nsleep 1000").await;
    w.until("the first word", |w| w.words(thing) == ["one"]).await;
    let (second, act) = say_now(thing, "say two");
    w.ok(act).await;
    w.ended(thing, 1).await;
    assert_eq!(w.sent(second), Some(Sent::Unsure));
    sleep(Duration::from_millis(5500)).await;
    w.say(thing, "say three").await;
    w.ended(thing, 2).await;
    let mut asks = Asks::other(folder.path()).await;
    timeout(Duration::from_secs(3), asks.until(Stays::Leaves)).await.expect("it waited twice");
    next(&mut host, &mut w).await;
    assert_eq!((w.words(thing), w.sent(second)), (vec!["one", "three"], Some(Sent::Unsure)));
}

#[tokio::test]
async fn a_shell_keeps_it_until_the_person_says_now() {
    let (folder, mut host, mut w, _) = desk().await;
    let shell = w.make(Kind::Terminal { shell: None }).await;
    let size = Size { cols: 80, rows: 24 };
    w.send(Up::Terminal { thing: shell, up: TerminalUp::Open { size, front: true, pen: None } });
    let me = std::env::current_exe().unwrap();
    w.until("the shell", |w| w.screens > 0).await;
    let mut asks = Asks::other(folder.path()).await;
    let one = Stays::Until { threads: 0, terminals: 1 };
    assert_eq!(asks.hears().await, one);
    assert!(timeout(Duration::from_secs(1), asks.ear.next::<Stays>()).await.is_err(), "it did not stay");
    asks.say(&me, true);
    asks.until(Stays::Leaves).await;
    assert!(host.over().success());
}

#[cfg(unix)]
#[tokio::test]
async fn an_idle_report_cannot_cut_off_a_new_turn_or_a_second_command() {
    use crate::terminal::pane::Pane;
    let (folder, mut host, mut w, thing) = desk().await;
    let shell = w.make(Kind::Terminal { shell: Some("/bin/sh -i".into()) }).await;
    let mut pane = Pane::open(folder.path(), shell);
    pane.until("the shell", |p| p.frames > 0).await;
    let mut asks = Asks::other(folder.path()).await;
    let idle = Stays::Until { threads: 0, terminals: 1 };
    // What opened the shell can still be on its way when its first picture is here.
    asks.until(idle).await;
    w.say(thing, "say started\nwait").await;
    w.until("the new turn", |w| w.words(thing) == ["started"]).await;
    asks.idle();
    assert_eq!(asks.hears().await, Stays::Until { threads: 1, terminals: 1 });
    let other = w.make(Kind::Terminal { shell: Some("/bin/sh -c 'echo running; read line'".into()) }).await;
    let mut second = Pane::open(folder.path(), other);
    second.sees("running").await;
    w.ok(Act::Stop { thing }).await;
    asks.until(Stays::Until { threads: 0, terminals: 2 }).await;
    asks.idle();
    assert!(timeout(Duration::from_millis(400), asks.ear.next::<Stays>()).await.is_err());
    second.write("done\r");
    asks.until(idle).await;
    asks.idle();
    assert_eq!(
        timeout(Duration::from_secs(5), asks.hears()).await.expect("idle shell blocked handover"),
        Stays::Leaves
    );
    assert!(host.over().success());
}

#[cfg(unix)]
#[tokio::test]
async fn a_terminal_accepted_before_its_shell_starts_keeps_the_engine_here() {
    use rustix::fs::{CWD, Mode, mkfifoat};
    use std::{fs, os::unix::fs::OpenOptionsExt};
    let (folder, mut host, mut w, _) = desk().await;
    let shell = w.make(Kind::Terminal { shell: Some("/bin/sh -c 'echo started; read word'".into()) }).await;
    // Pause the terminal thread reading its saved screen, after Open was accepted and before the shell exists.
    let file = folder.path().join("terminals").join(format!("{shell}.json"));
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    mkfifoat(CWD, &file, Mode::RUSR | Mode::WUSR).unwrap();
    let mut pane = crate::terminal::pane::Pane::open(folder.path(), shell);
    pane.until("the terminal connection", |p| p.welcomes > 0).await;
    let mut writer = fs::OpenOptions::new();
    writer.write(true).custom_flags(libc::O_NONBLOCK);
    let held = timeout(LONG_ENOUGH, async {
        loop {
            if let Ok(open) = writer.open(&file) {
                break open;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the terminal never opened its saved screen");
    let mut asks = Asks::other(folder.path()).await;
    assert_eq!(asks.hears().await, Stays::Until { threads: 1, terminals: 0 });
    drop(held);
    pane.sees("started").await;
    asks.until(Stays::Until { threads: 0, terminals: 1 }).await;
    pane.write("done\r");
    asks.until(Stays::Leaves).await;
    assert!(host.over().success());
}

#[cfg(unix)]
#[tokio::test]
async fn input_while_the_engine_checks_the_shell_invalidates_its_answer() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let folder = tempfile::tempdir().unwrap();
    // Only this engine waits after taking the process snapshot. The snapshot never goes to disk.
    let ps = folder.path().join("ps");
    fs::write(
        &ps,
        r#"#!/bin/sh
case "$*" in
  *tpgid=*)
    rows=$(/bin/ps "$@") || exit 1
    touch "$0.ready"
    while [ -f "$0.ready" ]; do sleep 0.02; done
    printf '%s\n' "$rows" ;;
  *) exec /bin/ps "$@" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&ps, fs::Permissions::from_mode(0o755)).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_nova-host"));
    cmd.env("PATH", format!("{}:/bin:/usr/bin", folder.path().display()));
    let mut host = Engine::launch(cmd, folder.path(), &["--pretend"]);
    let mut w = Window::open(folder.path());
    let thing = w.make(Kind::Terminal { shell: Some("/bin/sh -i".into()) }).await;
    let mut pane = crate::terminal::pane::Pane::open(folder.path(), thing);
    pane.until("the shell", |p| p.frames > 0).await;
    let mut asks = Asks::other(folder.path()).await;
    asks.until(Stays::Until { threads: 0, terminals: 1 }).await;
    asks.idle();
    let ready = ps.with_extension("ready");
    timeout(Duration::from_secs(5), async {
        while !ready.exists() {
            sleep(Duration::from_millis(20)).await
        }
    })
    .await
    .expect("the engine never checked the shell");
    pane.write("echo start$((40 + 2)); sleep 30\r");
    pane.sees("start42").await;
    fs::remove_file(ready).unwrap();
    // A second question on the same line cannot be answered until the first inspection has finished.
    let own = Path::new(env!("CARGO_BIN_EXE_nova-host"));
    asks.say(own, false);
    assert_eq!(asks.hears().await, Stays::Same);
    let mut finish = Asks::other(folder.path()).await;
    finish.say(&std::env::current_exe().unwrap(), true);
    finish.until(Stays::Leaves).await;
    assert!(host.over().success());
}

/// A build tool may give a helper no console at all. Closing ConPTY cannot reach that one.
#[cfg(windows)]
async fn command_ends(update: bool) {
    use crate::terminal::pane::Pane;
    use std::fs;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForMultipleObjects, WaitForSingleObject},
    };

    let (folder, mut host, mut w, _) = desk().await;
    let (project, moved) = (folder.path().join("project"), folder.path().join("moved"));
    fs::create_dir(&project).unwrap();
    let (workspace, id) = (WorkspaceId::new(), ThingId::new());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Build".into(), folder: Some(project.display().to_string()) }).await;
    // The helper ends by itself even when this test fails. The file counts starts across engines.
    let line = concat!(
        "cmd /d /c powershell -NoProfile -NonInteractive -Command \"",
        "$s = [Diagnostics.ProcessStartInfo]::new('ping.exe','-n 10 127.0.0.1'); ",
        "$s.UseShellExecute = $false; $s.CreateNoWindow = $true; $s.RedirectStandardOutput = $true; ",
        "$p = [Diagnostics.Process]::Start($s); Add-Content ran $p.Id; echo working; $p.WaitForExit()\"",
    );
    let kind = Kind::Terminal { shell: Some(line.into()) };
    w.ok(Act::Make { id, workspace, kind, name: None }).await;
    let mut pane = Pane::open(folder.path(), id);
    pane.sees("working").await;
    let ran = || fs::read_to_string(project.join("ran")).unwrap();
    // Windows can end the helper first. Its parents still hold the folder until they too have ended.
    let mut pid: u32 = ran().trim().parse().unwrap();
    let all = nova_first::programs().unwrap();
    let commands = ["ping", "powershell", "cmd"].map(|name| {
        let (_, parent, program) = all.iter().find(|it| it.0 == pid).unwrap();
        assert_eq!(program, name);
        // SAFETY: wait access only. The checked handle stays owned until after the last wait.
        let command = unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            assert!(!handle.is_null());
            let command = OwnedHandle::from_raw_handle(handle);
            assert_eq!(WaitForSingleObject(handle, 0), WAIT_TIMEOUT);
            command
        };
        pid = *parent;
        command
    });
    assert_eq!(pid, host.pid());
    let handles = commands.each_ref().map(AsRawHandle::as_raw_handle);
    // SAFETY: all three handles and the array remain valid for both waits.
    let wait = |ms| unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 1, ms) };
    assert!(fs::rename(&project, &moved).is_err(), "the command never held its folder");
    if update {
        let mut asks = Asks::other(folder.path()).await;
        assert_eq!(asks.hears().await, Stays::Until { threads: 0, terminals: 1 });
        asks.say(&std::env::current_exe().unwrap(), true);
        asks.until(Stays::Leaves).await;
        assert!(host.over().success());
    } else {
        host.kill();
    }
    let ended = wait(2_000);
    let free = fs::rename(&project, &moved);
    if ended == WAIT_TIMEOUT {
        wait(10_000);
    }
    assert_eq!(ended, WAIT_OBJECT_0, "the helper outlived the engine, moving the project gave {free:?}");
    free.unwrap();
    fs::rename(&moved, &project).unwrap();
    host.start_again();
    pane.until("a stopped command", |p| p.copy.now.as_ref().is_some_and(|now| now.ended.is_some())).await;
    assert_eq!(ran().lines().count(), 1, "opening it again repeated the command");
    if update {
        assert!(pane.screen().contains("working"), "the last words were lost: {}", pane.screen());
    }
}

#[cfg(windows)]
#[tokio::test]
async fn a_command_releases_its_folder_when_the_engine_dies() {
    command_ends(false).await;
}

#[cfg(windows)]
#[tokio::test]
async fn a_command_releases_its_folder_and_keeps_its_words_on_update() {
    command_ends(true).await;
}

#[tokio::test]
async fn said_now_a_turn_is_cut_off_and_one_that_waits_still_waits() {
    let (folder, mut host, mut w, thing) = desk().await;
    let other = w.thread_with(pick("slow")).await;
    w.say(thing, "say so far\nwait").await;
    w.until("its words", |w| w.words(thing) == ["so far"]).await;
    let (item, act) = say(other, "say hello");
    let Act::Say { thing: to, item: id, text, files, how, .. } = act else { unreachable!() };
    w.ok(Act::Say { thing: to, item: id, text, files, how, pick: Some(pick("slow")), chosen: vec![], by_hand: vec![] })
        .await;
    let mut asks = Asks::other(folder.path()).await;
    asks.until(Stays::Until { threads: 2, terminals: 0 }).await;
    asks.say(&std::env::current_exe().unwrap(), true);
    asks.until(Stays::Leaves).await;
    next(&mut host, &mut w).await;
    w.ended(thing, 1).await;
    assert_eq!((w.words(thing), w.ends(thing)), (vec!["so far"], vec![Why::CutOff]));
    assert_eq!(w.sent(item), Some(Sent::Waiting));
    std::fs::write(folder.path().join("go"), "").unwrap();
    w.ended(other, 1).await;
    assert_eq!((w.sent(item), times_told(folder.path(), "say hello")), (Some(Sent::Taken), 1));
}

#[tokio::test]
async fn it_stays_for_a_window_of_its_own_version_and_for_a_program_that_is_not_there() {
    let (folder, _host, mut w, thing) = desk().await;
    let byes = w.byes;
    let own = Path::new(env!("CARGO_BIN_EXE_nova-host"));
    for program in [own, &folder.path().join("nothing.exe")] {
        assert_eq!(Asks::of(folder.path(), program).await.hears().await, Stays::Same);
    }
    w.say(thing, "say still here").await;
    w.ended(thing, 1).await;
    assert_eq!((w.starts.len(), w.byes), (1, byes));
}

/// Ends with the test, also when that is red: one that is left behind holds the whole machine of the tests.
struct Ends(std::process::Child);

impl Drop for Ends {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// So it is with an app that is laid over the old one while its engine runs.
#[tokio::test]
async fn it_goes_for_a_newer_program_in_its_own_place() {
    let (folder, apart) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let own = Path::new(env!("CARGO_BIN_EXE_nova-host"));
    let place = apart.path().join(own.file_name().unwrap());
    std::fs::copy(own, &place).unwrap();
    let mut host = Ends(std::process::Command::new(&place).arg(folder.path()).arg("--pretend").spawn().unwrap());
    let mut window = Window::open(folder.path());
    window.thread().await;
    let mut asks = Asks::of(folder.path(), &place).await;
    assert_eq!(asks.hears().await, Stays::Same);

    std::fs::rename(&place, apart.path().join("old")).unwrap();
    std::fs::copy(own, &place).unwrap();
    let newer = std::fs::OpenOptions::new().append(true).open(&place).unwrap();
    newer.set_modified(std::time::SystemTime::now()).unwrap();
    let mut asks = Asks::of(folder.path(), &place).await;
    let mut said = asks.hears().await;
    // What it still does goes on first.
    while let Stays::Until { .. } = said {
        said = asks.hears().await;
    }
    if said == Stays::Same {
        host.0.kill().unwrap();
    }
    assert_eq!((said, host.0.wait().unwrap().success()), (Stays::Leaves, true));
}

/// Whatever moment it is killed at while it leaves, each message is told once and nobody misses a word.
#[tokio::test]
async fn killed_while_it_leaves_nothing_is_lost() {
    let (folder, mut host, mut w, thing) = desk().await;
    let mut whole = 0;
    for round in 0..25u32 {
        let words = format!("say round {round}");
        let ends = w.ends(thing).len();
        w.say(thing, &words).await;
        // Sometimes the turn still runs, sometimes it has just ended.
        if round % 2 == 0 {
            w.ended(thing, ends + 1).await;
        }
        let _asks = Asks::other(folder.path()).await;
        sleep(Duration::from_millis(u64::from(round * 7 % 60))).await;
        let starts = w.starts.len();
        host.kill_and_start();
        w.until("the engine again", |w| w.starts.len() > starts).await;
        // What was cut off goes on by itself, once, and then it is through.
        w.until("the end of the round", |w| w.ends(thing).len() > ends && !w.busy(thing)).await;
        let line = format!("say {words}");
        assert!(told(folder.path()).iter().filter(|l| **l == line).count() <= 1, "{round}: told twice");
        let sent = w.all(thing).filter_map(|i| w.sent_of(i)).last();
        // Whole at once, or gone on with.
        assert_eq!((sent, w.ends(thing).last()), (Some(Sent::Taken), Some(&Why::Done)));
        if w.ends(thing).len() == ends + 1 {
            assert_eq!(w.words(thing).last(), Some(&&*format!("round {round}")));
            whole += 1;
        } else {
            assert_eq!(w.ends(thing)[ends..], [Why::CutOff, Why::Done]);
            assert_eq!(w.words(thing).last(), Some(&"I went on"));
        }
        w.assert_closed(thing);
    }
    assert!(whole >= 13, "{whole}");
}
