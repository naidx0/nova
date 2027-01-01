//! What it takes to start a program, the same things on all three systems. By hand, for the numbers:
//! `Look: windows:engine:test(what_a_start_takes)` keeps them as `starts.md` in `pictures-<n>`, and so does one for a Mac.
//!
//! A small program that only says a line stands for whatever is started. It is built here, so it is the same everywhere. On Windows
//! each is started in every way that Windows has for its console:
//!
//!     hidden   a console of its own that nobody sees (`CREATE_NO_WINDOW`): a `conhost.exe` begins with it and ends with it
//!     none     no console at all (`DETACHED_PROCESS`)
//!
//! Milliseconds, the middle and 19 of 20: until the call to start it is back, until its first words are here, until it is over.
//!
//! `what_a_message_takes` asks the same of a message to an agent and of a terminal, and how long a short wait is in truth
//! (`message.md`).
#![allow(clippy::unwrap_used)]

use crate::{
    desk::{puppet::*, *},
    terminal::pane::Pane,
};
use nova_agents::Event;
use nova_model::*;
use std::{
    fmt::Write as _,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Barrier,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, Instant},
};

const ROUNDS: usize = 40;
/// It says a line. With a word it stays until its input ends.
const SMALL: &str = "fn main() { println!(\"here\"); if std::env::args().len() > 1 { let _ = std::io::stdin().read_line(&mut String::new()); } }";

#[cfg(windows)]
const WAYS: [(&str, u32); 2] = [("hidden", 0x0800_0000), ("none", 0x0000_0008)];
#[cfg(not(windows))]
const WAYS: [(&str, u32); 1] = [("usual", 0)];

fn way(command: &mut Command, flags: u32) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, flags);
    #[cfg(unix)]
    {
        _ = flags;
        std::os::unix::process::CommandExt::process_group(command, 0);
    }
}

fn ms(it: Duration) -> f64 {
    it.as_secs_f64() * 1e3
}

/// The middle and 19 of 20.
fn of(mut all: Vec<f64>) -> String {
    all.sort_by(f64::total_cmp);
    format!("{:.1} / {:.1}", all[all.len() / 2], all[(all.len() * 19 / 20).min(all.len() - 1)])
}

/// One start: until the call is back, until the first words, until it is over.
fn once(mut command: Command) -> [f64; 3] {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let began = Instant::now();
    let mut it = nova_first::alone(|| command.spawn()).unwrap();
    let back = ms(began.elapsed());
    let mut out = it.stdout.take().unwrap();
    let mut first = [0];
    let some = out.read(&mut first).unwrap();
    let said = ms(began.elapsed());
    out.read_to_end(&mut vec![]).unwrap();
    it.wait().unwrap();
    assert!(some == 1, "{command:?} said nothing");
    [back, said, ms(began.elapsed())]
}

fn git(folder: &Path, args: &[&str]) -> Command {
    let mut it = Command::new(own_git());
    it.current_dir(folder).env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_OPTIONAL_LOCKS", "0").args(args);
    it
}

/// Not the small program that Git for Windows puts before it, which starts this one.
fn own_git() -> PathBuf {
    let git = nova_changes::find("git").unwrap();
    let top = git.ancestors().nth(2).unwrap();
    let own = ["ucrt64", "mingw64"].map(|it| top.join(it).join("bin/git.exe")).into_iter().find(|it| it.is_file());
    own.unwrap_or(git)
}

/// As a person has it in their path. The shell of GitHub has git itself there.
fn found_git() -> PathBuf {
    let git = nova_changes::find("git").unwrap();
    git.ancestors().map(|it| it.join("cmd/git.exe")).find(|it| it.is_file()).unwrap_or(git)
}

fn project(room: &Path, files: usize) -> PathBuf {
    let at = room.join("shop");
    for n in 0..files {
        let to = at.join(format!("src/{}/{n}.txt", n % 20));
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, format!("line {n}\n").repeat(20)).unwrap();
    }
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A"],
        &["-c", "user.name=Kim", "-c", "user.email=kim@example.com", "commit", "-qm", "First"],
    ] {
        assert!(git(&at, args).output().unwrap().status.success());
    }
    at
}

/// How many programs run, and how many of them are the hosts of a console. And what those hold: bytes of their own, in MB.
#[cfg(windows)]
fn consoles() -> (usize, f64) {
    let ask = "$all = Get-Process conhost,openconsole -ErrorAction SilentlyContinue; \"$(@($all).Count) $(($all | Measure-Object PrivateMemorySize64 -Sum).Sum)\"";
    let said = Command::new("powershell").args(["-NoProfile", "-Command", ask]).output().unwrap();
    let said = String::from_utf8_lossy(&said.stdout);
    let mut it = said.split_whitespace().map(|it| it.parse::<f64>().unwrap_or_default());
    (it.next().unwrap_or_default() as usize, it.next().unwrap_or_default() / 1e6)
}

#[test]
#[ignore = "numbers, by hand"]
fn what_a_start_takes() {
    let room = tempfile::tempdir().unwrap();
    let mut out = format!(
        "{} {}, {} processors\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().unwrap()
    );
    let small = room.path().join(format!("small{}", std::env::consts::EXE_SUFFIX));
    fs::write(room.path().join("small.rs"), SMALL).unwrap();
    let built =
        Command::new("rustc").args(["-O", "-o"]).arg(&small).arg(room.path().join("small.rs")).status().unwrap();
    assert!(built.success());
    let at = project(room.path(), 300);
    let found = found_git();
    writeln!(out, "git is found in {}, and is itself {}", found.display(), own_git().display()).unwrap();

    // Every kind in every way, by turns, so that what else the computer does meets all of them.
    type Makes<'a> = Box<dyn Fn() -> Command + 'a>;
    let line = |line: &'static str| -> Makes {
        Box::new(move || {
            #[cfg(windows)]
            let it = {
                let mut it = Command::new("cmd.exe");
                std::os::windows::process::CommandExt::raw_arg(&mut it, format!("/d /s /c \"{line}\""));
                it
            };
            #[cfg(unix)]
            let it = {
                let mut it = Command::new("/bin/sh");
                it.args(["-c", line]);
                it
            };
            it
        })
    };
    let kinds: Vec<(&str, Makes)> = vec![
        ("a small program", Box::new(|| Command::new(&small))),
        ("a line for the shell", line("echo here")),
        (
            "git --version, as it is found",
            Box::new(|| {
                let mut it = Command::new(&found);
                it.current_dir(&at).arg("--version");
                it
            }),
        ),
        ("git --version", Box::new(|| git(&at, &["--version"]))),
        ("git rev-parse HEAD", Box::new(|| git(&at, &["rev-parse", "HEAD"]))),
        ("git status, 300 files", Box::new(|| git(&at, &["status", "--porcelain=v2", "--branch", "-z"]))),
        (
            "node, one line",
            Box::new(|| {
                let mut it = Command::new("node");
                it.args(["-e", "console.log('here')"]);
                it
            }),
        ),
    ];
    let mut rows = vec![vec![vec![]; WAYS.len()]; kinds.len()];
    for round in 0..ROUNDS + 2 {
        for (n, (_, makes)) in kinds.iter().enumerate() {
            for k in 0..WAYS.len() {
                let k = (k + round) % WAYS.len();
                let mut command = makes();
                way(&mut command, WAYS[k].1);
                let took = once(command);
                // The first two find nothing in memory.
                if round > 1 {
                    rows[n][k].push(took);
                }
            }
        }
    }
    writeln!(out, "\n| started | console | the call is back | first words | over |\n|---|---|---:|---:|---:|").unwrap();
    for (n, (name, _)) in kinds.iter().enumerate() {
        for (k, (how, _)) in WAYS.iter().enumerate() {
            let part = |at: usize| of(rows[n][k].iter().map(|it| it[at]).collect());
            writeln!(out, "| {name} | {how} | {} | {} | {} |", part(0), part(1), part(2)).unwrap();
        }
    }

    keeps("starts.md", &out);

    // Many at once, as when several sessions wake: each of ten wants eight programs, one after the other.
    writeln!(
        out,
        "\n| ten at once, eight starts each | console | all of them over | one: back | over |\n|---|---|---:|---:|---:|"
    )
    .unwrap();
    for (how, flags) in WAYS {
        for together in [true, false] {
            let (gate, took) = (Barrier::new(11), std::sync::Mutex::new(vec![]));
            let all = std::thread::scope(|scope| {
                for _ in 0..10 {
                    scope.spawn(|| {
                        gate.wait();
                        for _ in 0..8 {
                            let mut command = Command::new(&small);
                            way(&mut command, flags);
                            command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                            let began = Instant::now();
                            let it = if together { nova_first::alone(|| command.spawn()) } else { command.spawn() };
                            let back = ms(began.elapsed());
                            it.unwrap().wait_with_output().unwrap();
                            took.lock().unwrap().push([back, ms(began.elapsed())]);
                        }
                    });
                }
                gate.wait();
                Instant::now()
            });
            let all = ms(all.elapsed());
            let took = took.into_inner().unwrap();
            let part = |at: usize| of(took.iter().map(|it| it[at]).collect());
            let who = if together { "one after the other" } else { "without `alone`" };
            writeln!(out, "| {who} | {how} | {all:.0} | {} | {} |", part(0), part(1)).unwrap();
        }
    }

    keeps("starts.md", &out);

    // What looks for a program costs before it is started.
    let searches: [(&str, &dyn Fn() -> bool); 5] = [
        ("an agent that is not there is looked for", &|| {
            nova_agents::process::find(Path::new("not-there-at-all")).is_none()
        }),
        ("node is looked for", &|| nova_agents::process::find(Path::new("node")).is_some()),
        ("git is looked for", &|| nova_changes::find("git").is_some()),
        ("the folders where programs are", &|| !nova_agents::process::folders().is_empty()),
        ("all that runs on this computer", &|| nova_agents::runs::Look::now().is_whole()),
    ];
    writeln!(out, "\n{} folders in the path of an agent", nova_agents::process::folders().len()).unwrap();
    writeln!(out, "\n| | ms |\n|---|---:|").unwrap();
    for (name, does) in searches {
        let mut all = vec![];
        for _ in 0..ROUNDS {
            let began = Instant::now();
            assert!(does(), "{name}");
            all.push(ms(began.elapsed()));
        }
        writeln!(out, "| {name} | {} |", of(all)).unwrap();
    }

    keeps("starts.md", &out);
    terminals(&mut out);
    keeps("starts.md", &out);

    // What stays with each program that stays, as an agent does.
    #[cfg(windows)]
    {
        writeln!(out, "\n| ten small programs that stay | consoles more | MB of their own in these |\n|---|---:|---:|")
            .unwrap();
        for (how, flags) in WAYS {
            let was = consoles();
            let mut them: Vec<_> = (0..10)
                .map(|_| {
                    let mut command = Command::new(&small);
                    way(&mut command, flags);
                    let mut it = command.arg("stays").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
                    it.stdout.as_mut().unwrap().read_exact(&mut [0; 4]).unwrap();
                    it
                })
                .collect();
            std::thread::sleep(Duration::from_secs(2));
            let now = consoles();
            for it in &mut them {
                it.stdin.take().unwrap().write_all(b"\n").unwrap();
                it.wait().unwrap();
            }
            writeln!(out, "| {how} | {} | {:.1} |", now.0 as i64 - was.0 as i64, now.1 - was.1).unwrap();
        }
    }
    #[cfg(windows)]
    surroundings(&mut out, &at, &found);
    keeps("starts.md", &out);
}

/// What there is until now, so that it is there also when a later part never ends.
fn keeps(name: &str, out: &str) {
    println!("{out}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        fs::create_dir_all(&folder).unwrap();
        fs::write(Path::new(&folder).join(name), out).unwrap();
    }
}

/// What a program that git starts finds around it: behind the small program that Git for Windows puts before git, and without that
/// one. The path is as short as a window has it that was started from the desktop.
#[cfg(windows)]
fn surroundings(out: &mut String, at: &Path, found: &Path) {
    let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
    let path = std::env::join_paths([windows.join("System32"), windows, found.parent().unwrap().into()]).unwrap();
    for (name, git, flags) in [
        ("found, hidden", found.to_owned(), WAYS[0].1),
        ("own, hidden", own_git(), WAYS[0].1),
        ("own, none", own_git(), WAYS[1].1),
    ] {
        let mut it = Command::new(git);
        it.current_dir(at).env("PATH", &path).args([
            "-c",
            "alias.says=!env | sort; command -v git git-lfs ssh sh",
            "says",
        ]);
        for name in ["HOME", "MSYSTEM", "PLINK_PROTOCOL", "TERM"] {
            it.env_remove(name);
        }
        way(&mut it, flags);
        let said = it.output().unwrap();
        writeln!(out, "\n{name}: {}\n", said.status).unwrap();
        for line in String::from_utf8_lossy(&[said.stdout, said.stderr].concat()).lines() {
            let of = |name: &str| line.to_ascii_uppercase().starts_with(&format!("{name}="));
            if !line.contains('=')
                || ["PATH", "HOME", "MSYSTEM", "PLINK_PROTOCOL", "TERM", "TMPDIR", "MSYS", "SHLVL", "EXEPATH"]
                    .iter()
                    .any(|it| of(it))
            {
                writeln!(out, "    {line}").unwrap();
            }
        }
    }
}

/// A terminal until Nova has it, until something is drawn, and until its shell says what was typed into it at once.
fn terminals(out: &mut String) {
    use nova_terminal::pty::{Pty, Shell, start};
    #[cfg(windows)]
    let shells = ["cmd.exe", "powershell.exe -NoProfile", "powershell.exe"];
    #[cfg(target_os = "macos")]
    let shells = ["/bin/sh", "/bin/zsh -f", "/bin/zsh"];
    #[cfg(target_os = "linux")]
    let shells = ["/bin/sh", "/bin/bash --norc", "/bin/bash"];
    writeln!(
        out,
        "\n| a terminal | the call is back | something is drawn | what was typed is done |\n|---|---:|---:|---:|"
    )
    .unwrap();
    static TURN: AtomicUsize = AtomicUsize::new(0);
    for shell in shells {
        let mut took = [vec![], vec![], vec![]];
        for round in 0..12 {
            let mark = TURN.fetch_add(1, SeqCst) + 1000;
            let began = Instant::now();
            let size = nova_model::terminal::Size { cols: 120, rows: 30 };
            let Pty { mut output, mut input, hold, wait } = start(&Shell::of(Some(shell), None), size).unwrap();
            let back = ms(began.elapsed());
            let (says, said) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut some = [0; 4096];
                while let Ok(many @ 1..) = output.read(&mut some) {
                    if says.send((Instant::now(), some[..many].to_vec())).is_err() {
                        // Older Windows waits in the end of a console until all was read.
                        while let Ok(1..) = output.read(&mut some) {}
                        return;
                    }
                }
            });
            // The sum is in no echo of the line.
            let sum = if cfg!(windows) && !shell.starts_with("cmd") {
                format!("{mark} * 7\r")
            } else if cfg!(windows) {
                format!("set /a {mark} * 7\r\n")
            } else {
                format!("echo $(({mark} * 7))\r")
            };
            input.write_all(sum.as_bytes()).unwrap();
            let (mut all, mut first) = (String::new(), None);
            let wants = (mark * 7).to_string();
            while !all.contains(&wants) {
                let (when, some) =
                    said.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| panic!("{shell}: {all:?}"));
                first.get_or_insert(when);
                all.push_str(&String::from_utf8_lossy(&some));
            }
            let done = ms(began.elapsed());
            if round > 1 {
                took[0].push(back);
                took[1].push(ms(first.unwrap() - began));
                took[2].push(done);
            }
            hold.hang_up();
            // Where no one hears that, as below GitHub's own program.
            hold.kill();
            drop((hold, input, said));
            wait.done();
        }
        let [back, drawn, done] = took.map(of);
        writeln!(out, "| {shell} | {back} | {drawn} | {done} |").unwrap();
    }
}

/// How long a short wait is in truth. Windows ends one with the next beat of its clock, 64 in a second as long as the program asks for
/// no finer one.
async fn waits(out: &mut String) {
    writeln!(out, "\n| a wait of | `thread::sleep` | `recv_timeout` | `tokio::time::sleep` |\n|---|---:|---:|---:|")
        .unwrap();
    for long in [1, 2, 5, 8, 10, 20, 50].map(Duration::from_millis) {
        let mut took = [vec![], vec![], vec![]];
        let (_tell, hears) = std::sync::mpsc::channel::<()>();
        for _ in 0..ROUNDS {
            let began = Instant::now();
            std::thread::sleep(long);
            took[0].push(ms(began.elapsed()));
            let began = Instant::now();
            _ = hears.recv_timeout(long);
            took[1].push(ms(began.elapsed()));
            // Not at once after the other two, which end with a beat.
            std::thread::sleep(Duration::from_millis(3));
            let began = Instant::now();
            tokio::time::sleep(long).await;
            took[2].push(ms(began.elapsed()));
        }
        let [a, b, c] = took.map(of);
        writeln!(out, "| {} ms | {a} | {b} | {c} |", long.as_millis()).unwrap();
    }
}

/// What the store writes for one small change.
fn writes(out: &mut String, room: &Path) {
    use nova_store::{Keep, Store};
    let mut store = Store::open(&room.join("writes.db")).unwrap();
    writeln!(out, "\n| a small change is kept | ms |\n|---|---:|").unwrap();
    for (name, keep) in [("when Nova dies", Keep::Soon), ("when the power fails", Keep::Disk)] {
        let all = (0..ROUNDS).map(|n| {
            let began = Instant::now();
            let space = Workspace::new(WorkspaceId::new(), format!("Shop {n}"), None, n as Ms);
            store.write(keep, |w| w.put_workspace(space)).unwrap();
            ms(began.elapsed())
        });
        writeln!(out, "| {name} | {} |", of(all.collect())).unwrap();
    }
}

/// From Enter on, with an agent that is in this process and answers at once: all of it is Nova's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "numbers, by hand"]
async fn what_a_message_takes() {
    let mut out = format!(
        "{} {}, {} processors\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::thread::available_parallelism().unwrap()
    );
    waits(&mut out).await;
    let room = tempfile::tempdir().unwrap();
    writes(&mut out, room.path());
    keeps("message.md", &out);

    writeln!(
        out,
        "\n| where | message | the agent has it | its first word is in the window | on the way | the next word | it is over \
         |\n|---|---|---:|---:|---:|---:|---:|"
    )
    .unwrap();
    for (called, files) in
        [("no folder", 0), ("a folder without git", 40), ("a small project", 40), ("2,000 files", 2_000)]
    {
        let room = tempfile::tempdir().unwrap();
        let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
        let _host = Here::start(room.path(), &[&agent]);
        let mut w = Window::open(room.path());
        let at = (files > 0).then(|| {
            let at = project(room.path(), files);
            if called == "a folder without git" {
                fs::remove_dir_all(at.join(".git")).unwrap();
            }
            at
        });
        let (space, id) = (WorkspaceId::new(), ThingId::new());
        let folder = at.as_ref().map(|it| it.display().to_string());
        w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder }).await;
        let kind = Kind::Thread { pick: Some(pick_of("a")) };
        w.ok(Act::Make { id, workspace: space, kind, name: Some("Clerk".into()) }).await;
        w.look_at(id).await;
        w.wait(1_000).await;
        let (mut it, mut took) = (None, vec![]);
        for nth in 1..=22 {
            let (_, act) = say(id, "Are we open on Sundays?");
            let began = Instant::now();
            w.send(Up::Do(Do { id: ActId::new(), act }));
            if it.is_none() {
                it = Some(programs.next().await);
            }
            let p = it.as_mut().unwrap();
            let key = p.begin().await;
            let has = ms(began.elapsed());
            let said = Instant::now();
            p.words(&key, "Until").await;
            w.until("its first word", |w| w.words(id).len() == nth).await;
            let (first, way) = (ms(began.elapsed()), ms(said.elapsed()));
            let said = Instant::now();
            p.words(&key, " six.").await;
            w.until("the next word", |w| w.words(id).last().is_some_and(|it| it.ends_with("six."))).await;
            let next = ms(said.elapsed());
            // So it has something to look at, as after most turns.
            if let Some(at) = &at {
                fs::write(at.join("src/1/new.txt"), format!("{nth}\n")).unwrap();
            }
            let said = Instant::now();
            p.tell(Event::Ended(Some(key), Why::Done)).await;
            w.ended(id, nth).await;
            took.push([has, first, way, next, ms(said.elapsed())]);
            w.wait(400).await;
        }
        for (name, some) in [("the first", &took[..1]), ("from the third on", &took[2..])] {
            let part = |at: usize| of(some.iter().map(|it| it[at]).collect());
            let all: Vec<_> = (0..5).map(part).collect();
            writeln!(out, "| {called} | {name} | {} |", all.join(" | ")).unwrap();
        }
        keeps("message.md", &out);
    }

    // A terminal: a key until its letter is there, and how many pictures come in a second while a program writes without end.
    let room = tempfile::tempdir().unwrap();
    let _host = Here::start(room.path(), &[]);
    let mut w = Window::open(room.path());
    let shell = if cfg!(windows) { "cmd.exe" } else { "/bin/sh" };
    let thing = w.make(Kind::Terminal { shell: Some(shell.into()) }).await;
    let mut pane = Pane::open(room.path(), thing);
    pane.wait(1_500).await;
    let mut keys = vec![];
    for n in 0..ROUNDS {
        let letter = char::from(b'a' + (n % 26) as u8);
        let before = pane.screen().matches(letter).count();
        let began = Instant::now();
        pane.write(&letter.to_string());
        pane.until("the letter", |p| p.screen().matches(letter).count() > before).await;
        keys.push(ms(began.elapsed()));
        pane.wait(60).await;
    }
    // What was typed is no command.
    pane.write("\u{3}");
    pane.wait(500).await;
    let endless =
        if cfg!(windows) { "for /l %i in (1,1,1000000) do @echo line %i\r" } else { "while :; do echo line; done\r" };
    pane.write(endless);
    pane.wait(1_000).await;
    let (before, began) = (pane.frames, Instant::now());
    pane.wait(3_000).await;
    let each = (pane.frames - before) as f64 / began.elapsed().as_secs_f64();
    writeln!(out, "\n| a terminal | |\n|---|---:|\n| a key until its letter is there, ms | {} |", of(keys)).unwrap();
    writeln!(out, "| pictures in a second while a program writes without end | {each:.0} |").unwrap();
    keeps("message.md", &out);
}
