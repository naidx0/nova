//! Windows puts a program of its Store into a job of its own and not into that of whoever starts it. `winget` is one that
//! GitHub's Windows has too. It begins asleep here, so that it stays.
use super::*;
use std::os::windows::process::CommandExt;
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

const ROLE: &str = "NOVA_STORE_ROLE";
/// The file into which one in a terminal says its number.
const SAYS: &str = "NOVA_STORE_SAYS";

fn winget() -> Option<PathBuf> {
    let it = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Microsoft/WindowsApps/winget.exe");
    fs::symlink_metadata(&it).is_ok().then_some(it)
}

fn asleep() -> std::process::Child {
    let mut it = std::process::Command::new(winget().unwrap());
    it.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    it.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap()
}

fn asks_for_a_console() -> std::process::Child {
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;
    std::process::Command::new(winget().unwrap()).creation_flags(CREATE_SUSPENDED | CREATE_NEW_CONSOLE).spawn().unwrap()
}

/// Not a test: the agent of the tests below, and its commands. Each line that the agent hears is how it is to start one.
#[test]
fn plays_an_agent_or_its_command() {
    let Ok(role) = env::var(ROLE) else { return };
    println!();
    let command = |role: &str| {
        let mut it = std::process::Command::new(env::current_exe().unwrap());
        it.args(["--exact", "process::store_tests::plays_an_agent_or_its_command", "--nocapture"]).env(ROLE, role);
        it.stdin(Stdio::null()).creation_flags(CREATE_NO_WINDOW).spawn().unwrap()
    };
    match role.as_str() {
        "agent" => {
            println!("\"ready\"");
            for line in std::io::stdin().lines() {
                match serde_json::from_str::<String>(&line.unwrap()).unwrap().as_str() {
                    "itself" => println!("{}", asleep().id()),
                    // One of the Store for the person, as `start pwsh` does it: with a console of its own.
                    "console" => println!("{}", asks_for_a_console().id()),
                    other => _ = command(other),
                }
            }
        }
        "stays" => {
            println!("{}", asleep().id());
            std::thread::sleep(Duration::from_secs(120));
        }
        // One that is in the job, as nearly all are.
        "usual" => {
            println!("{}", std::process::id());
            std::thread::sleep(Duration::from_secs(120));
        }
        // For the person to look at, as `start` in a shell does it: the Terminal of the Store with a shell in it. Windows itself
        // starts that one, and only the shell in it has our word.
        "terminal" => println!("{}", shows(terminal().unwrap(), &["cmd", "/k", "title of the person"])),
        // One with a window, by a command that is gone at once.
        "window" => println!("{}", shows("charmap".into(), &[])),
        // The same with an ordinary program, by one that stays.
        "ordinary" => {
            println!("{}", shows("charmap".into(), &[]));
            std::thread::sleep(Duration::from_secs(120));
        }
        // A program with windows whose first one takes its time, by a command that is gone at once.
        "late" => {
            let file = env::temp_dir().join(format!("{}.vbs", uuid::Uuid::now_v7()));
            fs::write(&file, "WScript.Sleep 14000\r\nMsgBox \"of the person\"\r\n").unwrap();
            println!("{}", shows("wscript".into(), &["//NoLogo", file.to_str().unwrap()]));
        }
        // As `start cmd` does it: a shell with a window of its own. This one has just begun, and its window is not there.
        "shell" => {
            use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;
            let mut it = std::process::Command::new("cmd");
            println!("{}", it.creation_flags(CREATE_NEW_CONSOLE | CREATE_SUSPENDED).spawn().unwrap().id());
        }
        "opened" => {
            let opens = "(Start-Process cmd -ArgumentList '/k title of the person' -PassThru).Id";
            let mut it = std::process::Command::new("powershell");
            _ = it.args(["-NoProfile", "-Command", opens]).status().unwrap();
        }
        // What the person starts at the prompt of a terminal that an agent had opened for them, before they close it.
        "theirs" => fs::write(env::var_os(SAYS).unwrap(), other().id().to_string()).unwrap(),
        // So many others that nobody stands over.
        many if many.parse::<usize>().is_ok() => (0..many.parse().unwrap()).for_each(|_| println!("{}", other().id())),
        _ => println!("{}", asleep().id()),
    }
}

fn terminal() -> Option<PathBuf> {
    let it = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Microsoft/WindowsApps/wt.exe");
    fs::symlink_metadata(&it).is_ok().then_some(it)
}

fn shows(it: PathBuf, args: &[&str]) -> u32 {
    let mut it = std::process::Command::new(it);
    it.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap().id()
}

/// Those that have a window on the screen, and carry the word of this session.
fn shown(session: uuid::Uuid) -> Vec<u32> {
    let told = |id: &u32| nova_first::told(*id, runs::SESSION).is_some_and(|it| it == session.to_string());
    runs::windows().into_iter().filter(told).collect()
}

/// What there is of it, for whoever reads why it was red.
fn terminals() -> String {
    let (windows, mut all) = (runs::windows(), nova_first::programs().unwrap_or_default());
    all.retain(|it| ["wt", "terminal", "console", "cmd", "conhost"].iter().any(|name| it.2.contains(name)));
    let one = |(id, over, name): &(u32, u32, String)| {
        let (file, told) = (runs::file(*id), nova_first::told(*id, runs::SESSION));
        let opens = file.as_ref().map(|it| fs::File::open(it).err().map(|it| it.to_string()));
        format!("\n{id} of {over} {name}, window {}, word {told:?}, {file:?} {opens:?}", windows.contains(id))
    };
    format!("{} windows{}", windows.len(), all.iter().map(one).collect::<String>())
}

fn other() -> std::process::Child {
    let mut it = std::process::Command::new("cmd");
    it.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    it.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap()
}

/// The numbers that one in this role says before it is gone. Not to the end of what it says: whoever it started has that end
/// of the pipe too.
fn said(role: &str, session: Option<uuid::Uuid>, many: usize) -> Vec<u32> {
    let mut it = std::process::Command::new(env::current_exe().unwrap());
    it.args(["--exact", "process::store_tests::plays_an_agent_or_its_command", "--nocapture"]).env(ROLE, role);
    it.env_remove(runs::SESSION).envs(session.map(|it| (runs::SESSION, it.to_string())));
    let mut it = it.creation_flags(CREATE_NO_WINDOW).stdout(Stdio::piped()).spawn().unwrap();
    let lines = std::io::BufRead::lines(std::io::BufReader::new(it.stdout.take().unwrap()));
    let all = lines.filter_map(|it| it.unwrap().parse().ok()).take(many).collect();
    it.wait().unwrap();
    all
}

struct Ends(Vec<(u32, Option<i64>)>);

impl Ends {
    fn with(&mut self, id: u32) -> u32 {
        self.0.push((id, runs::born(id)));
        id
    }
}

/// Also when it failed nothing of it stays.
impl Drop for Ends {
    fn drop(&mut self) {
        for (id, born) in &self.0 {
            if born.is_some() && runs::born(*id) == *born {
                _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
            }
        }
    }
}

async fn agent(session: uuid::Uuid) -> Process {
    plays(&[(ROLE, "agent".to_owned()), (runs::SESSION, session.to_string())]).await
}

async fn plays(env: &[(&str, String)]) -> Process {
    let program = Program { path: env::current_exe().unwrap(), ..Program::default() };
    let args = ["--exact", "process::store_tests::plays_an_agent_or_its_command", "--nocapture"].map(str::to_owned);
    let env: Vec<_> = env.iter().map(|it| (it.0.to_owned(), it.1.clone())).collect();
    let mut it = Process::start(&program, &args, &env::temp_dir(), &env).unwrap();
    assert_eq!(it.lines.recv().await.unwrap(), "ready");
    it
}

const WAYS: [&str; 3] = ["itself", "stays", "goes"];

async fn starts(it: &mut Process, how: &str, ends: &mut Ends) -> u32 {
    it.write(&how.into());
    ends.with(it.lines.recv().await.unwrap().as_u64().unwrap() as u32)
}

async fn until(what: &str, mut is: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !is() {
        assert!(Instant::now() < end, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn lives(id: u32) -> bool {
    runs::born(id).is_some()
}

fn has(all: &[Ran], id: u32) -> bool {
    all.iter().any(|it| it.all.iter().any(|it| it.id == id))
}

/// Seen on 1 January: what an agent ran with PowerShell 7 went on after Stop, and Nova said that nothing runs.
#[tokio::test]
async fn what_an_agent_runs_from_the_store_is_known_and_ends_with_its_stop() {
    if winget().is_none() {
        assert!(env::var_os("CI").is_none(), "nothing of the Store is on this computer");
        return;
    }
    let (session, mut ends) = (uuid::Uuid::now_v7(), Ends(vec![]));
    let mut it = agent(session).await;
    // The person's own, and a server that the agent has for itself. Nobody has looked yet.
    let mine = ends.with(asleep().id());
    let helper = starts(&mut it, "itself", &mut ends).await;
    let keep = it.members().unwrap();
    assert!(it.own.set(keep.clone()).is_ok());
    assert!(keep.contains(&helper), "its own helper is not among {keep:?}");
    for how in WAYS {
        let id = starts(&mut it, how, &mut ends).await;
        until(&format!("{how}: it runs, and the agent has no command"), || has(&it.commands(&keep).unwrap(), id)).await;
        assert!(it.tree.members().unwrap().contains(&id), "{how}: it is no member");
        let all: Vec<_> = runs::all().into_iter().filter(|it| it.session == session).collect();
        assert!(has(&all, id) && !has(&all, helper) && !has(&all, mine), "{how}: {all:?}");
        assert!(it.stop_commands(&keep).await, "{how}: it is still running");
        until(&format!("{how}: it lives on after Stop"), || !lives(id)).await;
    }
    // A later Stop is not for what went on behind an earlier turn, also when nobody has seen that yet.
    let behind = starts(&mut it, "goes", &mut ends).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let keep = it.members().unwrap();
    let now = starts(&mut it, "goes", &mut ends).await;
    assert!(it.stop_commands(&keep).await);
    until("the one of this turn lives on", || !lives(now)).await;
    assert!(lives(behind) && lives(helper) && lives(mine), "it ended what it was not for");
    drop(it);
    until("the agent is gone and its own live on", || !lives(behind) && !lives(helper)).await;
    assert!(lives(mine), "it ended what the person had started");
}

/// An agent opened a terminal for the person, who goes on in it. That one is of the Store, and nothing that Nova ends takes it
/// away: not a Stop, not the end of the agent, not the next engine after one that was killed.
#[tokio::test]
async fn a_window_of_the_store_that_an_agent_opened_is_the_persons() {
    if terminal().is_none() {
        let there = fs::read_dir(PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()).join("Microsoft/WindowsApps"));
        let there: Vec<_> = there.into_iter().flatten().flatten().map(|it| it.file_name()).collect();
        assert!(env::var_os("CI").is_none(), "no terminal of the Store is on this computer: {there:?}");
        return;
    }
    let (session, mut ends) = (uuid::Uuid::now_v7(), Ends(vec![]));
    let mut it = agent(session).await;
    let keep = it.members().unwrap();
    assert!(it.own.set(keep.clone()).is_ok());
    _ = starts(&mut it, "terminal", &mut ends).await;
    // Before its window is there, too.
    let end = Instant::now() + Duration::from_secs(30);
    let under = loop {
        assert!(it.stop_commands(&keep).await);
        let windows = shown(session);
        let procs = runs::procs();
        let shell = |it: &&runs::Proc| windows.contains(&it.id) && runs::line(it.id).concat().contains("title of");
        if let Some(shell) = procs.iter().find(shell) {
            break [shell.parent, shell.id, said("window", Some(session), 1)[0]];
        }
        if Instant::now() > end {
            let said = terminals();
            shown(session).iter().for_each(|id| _ = ends.with(*id));
            panic!("it never showed: {said}");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    // Not the Terminal itself: it is one program for all its windows, and others can be in it. It closes with its shell.
    under[1..].iter().for_each(|id| _ = ends.with(*id));
    // That one is in no job of ours and nobody stands over it, as with any of the Store that `start` has opened.
    until("its window is not there", || shown(session).contains(&under[2])).await;
    assert_eq!((runs::kind(under[2]), runs::kind(under[1])), (Some(2), Some(3)), "a file says what it is made for");
    let helper = starts(&mut it, "goes", &mut ends).await;
    let named: Vec<_> = it.commands(&keep).unwrap();
    assert!(has(&named, helper) && !under.iter().any(|id| has(&named, *id)), "{named:?}");
    assert!(it.stop_commands(&keep).await);
    until("what has no window lives on", || !lives(helper)).await;
    assert_eq!(under.map(lives), [true; 3], "a Stop ended it");
    drop(it);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(under.map(lives), [true; 3], "the end of the agent ended it");
    // One of which nobody knows who started it is named, and the person can end it.
    let left = ends.with(said("goes", Some(session), 1)[0]);
    let all: Vec<_> = runs::all().into_iter().filter(|it| it.session == session).collect();
    assert!(has(&all, left) && !under.iter().any(|id| has(&all, *id)), "{all:?}");
    assert!(all.iter().all(runs::stop));
    assert_eq!((under.map(lives), lives(left)), ([true; 3], false), "it ended with that one");
    // An engine that was killed wrote this down before anybody saw a window.
    let ids = under.map(|id| (id, runs::born(id).unwrap()));
    runs::end_those(&ids[2..]);
    assert_eq!(under.map(lives), [true; 3], "the next engine ended it");
}

/// The agent of these has just begun, and nobody has looked at anything yet.
async fn rests() -> (uuid::Uuid, Process, Vec<u32>) {
    let session = uuid::Uuid::now_v7();
    let it = agent(session).await;
    let keep = it.members().unwrap();
    assert!(it.own.set(keep.clone()).is_ok());
    (session, it, keep)
}

/// The list of all programs is from a moment ago, the job is asked now. Meanwhile a shell of the person has gone and a command
/// of the agent has got its number: what that shell had started is still the person's.
#[tokio::test]
async fn what_a_shell_of_the_person_left_is_theirs_when_a_command_gets_its_number() {
    let (mut ends, (_, mut it, _keep)) = (Ends(vec![]), rests().await);
    let mine = ends.with(other().id());
    tokio::time::sleep(Duration::from_millis(50)).await;
    let command = starts(&mut it, "usual", &mut ends).await;
    let mut before = runs::procs();
    let born = before.iter().find(|it| it.id == mine).unwrap().born;
    for one in &mut before {
        if one.id == command {
            (one.parent, one.born) = (0, born - 20);
        } else if one.id == mine {
            one.parent = command;
        }
    }
    let named = it.tree.sees(&before).unwrap().contains(&mine);
    it.tree.end();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((named, lives(mine)), (false, true), "it was taken for the agent's, and ended with it");
}

/// A command of the agent has ended. Later a shell of the person in a terminal that the agent had opened gets its number, starts
/// something and ends too: that began after the command was gone, so the command cannot have started it.
#[tokio::test]
async fn what_began_after_a_command_was_gone_is_not_by_that_command() {
    let (mut ends, (session, mut it, _keep)) = (Ends(vec![]), rests().await);
    let command = starts(&mut it, "usual", &mut ends).await;
    assert!(it.tree.sees(&runs::procs()).unwrap().contains(&command), "the command is not in the job");
    assert!(
        std::process::Command::new("taskkill")
            .args(["/F", "/PID", &command.to_string()])
            .output()
            .unwrap()
            .status
            .success()
    );
    until("the command lives on", || !lives(command)).await;
    _ = it.tree.sees(&runs::procs()).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mine = ends.with(said("1", Some(session), 1)[0]);
    // Nobody can ask Windows for a number. So only this is changed: who started it, and that one is gone as well.
    let mut list = runs::procs();
    assert!(list.iter().all(|it| it.id != command), "somebody has the number now, this says nothing");
    list.iter_mut().filter(|it| it.id == mine).for_each(|it| it.parent = command);
    let named = it.tree.sees(&list).unwrap().contains(&mine);
    it.tree.end();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((named, lives(mine)), (false, true), "it was taken for the agent's, and ended with it");
}

/// Commands of the agent have ended. Later a shell of the person in a terminal that the agent had opened gets the number of one,
/// starts something and ends too: that began after the command was gone, so the command cannot have started it. Windows says who
/// started it, so here it really gives such a number again.
#[tokio::test]
async fn a_number_that_windows_gives_again_is_not_that_of_the_command_before() {
    let (mut ends, (session, mut it, _keep)) = (Ends(vec![]), rests().await);
    let mut commands = vec![];
    for _ in 0..40 {
        commands.push(starts(&mut it, "usual", &mut ends).await);
    }
    let known = it.tree.sees(&runs::procs()).unwrap();
    assert!(commands.iter().all(|id| known.contains(id)), "not all are in the job");
    let mut kill = std::process::Command::new("taskkill");
    kill.arg("/F").args(commands.iter().flat_map(|id| ["/PID".to_owned(), id.to_string()]));
    assert!(kill.output().unwrap().status.success());
    until("the commands live on", || !commands.iter().any(|id| lives(*id))).await;
    _ = it.tree.sees(&runs::procs()).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (end, mut tries) = (Instant::now() + Duration::from_secs(90), 0);
    let mine = loop {
        assert!(Instant::now() < end, "Windows gave none of the numbers again in {tries} tries, this says nothing");
        tries += 1;
        let id = ends.with(said("1", Some(session), 1)[0]);
        if nova_first::start(id, runs::SESSION).is_some_and(|it| commands.contains(&it.by)) {
            break id;
        }
    };
    println!("the number came again after {tries} tries");
    let named = it.tree.sees(&runs::procs()).unwrap().contains(&mine);
    it.tree.end();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!((named, lives(mine)), (false, true), "it was taken for the agent's, and ended with it");
}

/// A large program, or a busy computer: what an agent opened for the person has no window yet after ten seconds.
#[tokio::test]
async fn a_program_whose_window_takes_longer_than_ten_seconds_is_the_persons() {
    let (mut ends, (session, it, keep)) = (Ends(vec![]), rests().await);
    let id = ends.with(said("late", Some(session), 1)[0]);
    tokio::time::sleep(Duration::from_millis(11_000)).await;
    assert!(lives(id) && !runs::windows().contains(&id), "this says nothing: it ended, or its window is there");
    let named = has(&it.commands(&keep).unwrap(), id);
    assert!(it.stop_commands(&keep).await);
    assert_eq!((named, lives(id)), (false, true), "a Stop ended it just before its window came");
}

/// So does a program that goes to the corner of the screen when one closes its window. The engine that knew the window is gone.
#[tokio::test]
async fn a_program_that_has_put_its_window_away_is_the_persons() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, SW_HIDE, ShowWindow};
    let (mut ends, (session, it, keep)) = (Ends(vec![]), rests().await);
    let id = ends.with(said("window", Some(session), 1)[0]);
    let began = Instant::now();
    until("its window is not there", || runs::windows().contains(&id)).await;
    let mut window = std::ptr::null_mut();
    loop {
        let mut of = 0;
        // SAFETY: the system says each window by its number, and asks for the next one behind that.
        unsafe {
            window = FindWindowExW(std::ptr::null_mut(), window, std::ptr::null(), std::ptr::null());
            if window.is_null() {
                break;
            }
            GetWindowThreadProcessId(window, &raw mut of);
            if of == id {
                ShowWindow(window, SW_HIDE);
            }
        }
    }
    until("its window is still there", || !runs::windows().contains(&id)).await;
    tokio::time::sleep(Duration::from_millis(11_000).saturating_sub(began.elapsed())).await;
    let named = has(&it.commands(&keep).unwrap(), id);
    assert!(it.stop_commands(&keep).await);
    assert_eq!((named, lives(id)), (false, true), "a Stop ended it");
}

/// `start cmd`, or PowerShell 7: the file says that it is one for a console, and its window is not there yet.
#[tokio::test]
async fn a_shell_in_a_window_of_its_own_is_the_persons_from_its_first_moment() {
    let (mut ends, (session, it, keep)) = (Ends(vec![]), rests().await);
    let id = ends.with(said("shell", Some(session), 1)[0]);
    assert!(it.stop_commands(&keep).await);
    assert!(lives(id), "a Stop ended it before its window came");
}

/// The same once it stands there. Windows draws it itself, or gives it to the Terminal: then the window is that one's.
#[tokio::test]
async fn a_shell_in_a_window_of_its_own_stays_the_persons() {
    let (mut ends, (session, it, keep)) = (Ends(vec![]), rests().await);
    let startup = "HKCU\\Console\\%%Startup";
    // Only on a machine that is thrown away: this is a setting of the person.
    let ways = if env::var_os("CI").is_some() && terminal().is_some() { 2 } else { 1 };
    let mut wrong = vec![];
    for way in 0..ways {
        if way == 1 {
            let to = [
                ("DelegationConsole", "{2EACA947-7F5F-4CFA-BA87-8F7FBEEFBE69}"),
                ("DelegationTerminal", "{E12CFF52-A866-4C77-9A90-F570A7AA2C6B}"),
            ];
            for (name, id) in to {
                let args = ["add", startup, "/v", name, "/t", "REG_SZ", "/d", id, "/f"];
                assert!(std::process::Command::new("reg").args(args).output().unwrap().status.success());
            }
        }
        let id = ends.with(said("opened", Some(session), 1)[0]);
        tokio::time::sleep(Duration::from_secs(6)).await;
        let (window, all) = (runs::windows().contains(&id), terminals());
        assert!(it.stop_commands(&keep).await);
        if !lives(id) {
            wrong.push(format!("{}, a window of its own {window}: {all}", ["Windows", "the Terminal"][way]));
        } else {
            println!("{} holds, a window of its own {window}: {all}", ["Windows", "the Terminal"][way]);
        }
    }
    assert!(wrong.is_empty(), "a Stop ended it: {}", wrong.join("\n"));
}

/// An agent opened a terminal for the person. They started something there that goes on by itself, and closed the terminal.
#[tokio::test]
async fn what_the_person_started_in_a_terminal_that_an_agent_had_opened_is_theirs() {
    let Some(terminal) = terminal() else {
        assert!(env::var_os("CI").is_none(), "no terminal of the Store is on this computer");
        return;
    };
    let (mut ends, (session, it, keep)) = (Ends(vec![]), rests().await);
    let says = env::temp_dir().join(uuid::Uuid::now_v7().to_string());
    let me = env::current_exe().unwrap().display().to_string();
    let mut opens = std::process::Command::new(terminal);
    opens.args(["cmd", "/c", &me, "--exact", "process::store_tests::plays_an_agent_or_its_command", "--nocapture"]);
    opens.env(ROLE, "theirs").env(SAYS, &says).env(runs::SESSION, session.to_string());
    opens.spawn().unwrap().wait().unwrap();
    let number = || fs::read_to_string(&says).ok()?.parse::<u32>().ok();
    let end = Instant::now() + Duration::from_secs(30);
    let id = loop {
        if let Some(id) = number() {
            break ends.with(id);
        }
        assert!(Instant::now() < end, "the terminal never opened: {}", terminals());
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    // Its shell has gone by then, and the terminal with it.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let word = nova_first::told(id, runs::SESSION);
    let named = has(&it.commands(&keep).unwrap(), id);
    assert!(it.stop_commands(&keep).await);
    assert_eq!((named, lives(id)), (false, true), "a Stop ended what the person had started. Its word: {word:?}");
}

/// This one the agent started itself, so whose it is nobody has to guess. What it is for decides.
#[tokio::test]
async fn one_of_the_store_with_a_console_of_its_own_is_the_persons() {
    if winget().is_none() {
        return;
    }
    let (mut ends, (_, mut it, keep)) = (Ends(vec![]), rests().await);
    let (mine, its) = (starts(&mut it, "console", &mut ends).await, starts(&mut it, "itself", &mut ends).await);
    let all = it.commands(&keep).unwrap();
    assert!(has(&all, its) && !has(&all, mine), "{all:?}");
    assert!(it.stop_commands(&keep).await);
    until("its own lives on", || !lives(its)).await;
    assert!(lives(mine), "a Stop ended it");
    drop(it);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(lives(mine), "the end of the agent ended it");
}

/// Nobody looked meanwhile.
#[tokio::test]
async fn what_an_agent_runs_from_the_store_ends_with_its_program() {
    if winget().is_none() {
        return;
    }
    let mut ends = Ends(vec![]);
    for how in WAYS {
        let (mut first, mut second) = (agent(uuid::Uuid::now_v7()).await, agent(uuid::Uuid::now_v7()).await);
        let (id, other) = (starts(&mut first, how, &mut ends).await, starts(&mut second, how, &mut ends).await);
        // Its command is gone by then.
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(first);
        until(&format!("{how}: it lives on"), || !lives(id)).await;
        assert!(lives(other), "{how}: it was of another agent");
    }
}

/// The engine goes, and nothing of it gets to let go of its agents.
#[tokio::test]
async fn what_an_agent_runs_from_the_store_ends_when_the_engine_leaves() {
    if winget().is_none() {
        return;
    }
    let mut ends = Ends(vec![]);
    let mut it = agent(uuid::Uuid::now_v7()).await;
    let mut all = vec![];
    for how in WAYS {
        all.push(starts(&mut it, how, &mut ends).await);
    }
    let mine = ends.with(asleep().id());
    runs::leaves();
    until("one lives on", || !all.iter().any(|id| lives(*id))).await;
    assert!(lives(mine));
}

/// An engine that was killed ends nothing, and nobody is there any more whom it could be found by.
#[test]
fn what_is_left_of_the_store_is_found_by_its_word_and_can_be_ended() {
    if winget().is_none() {
        return;
    }
    let (session, mut ends) = (uuid::Uuid::now_v7(), Ends(vec![]));
    let id = ends.with(said("goes", Some(session), 1)[0]);
    let mine = ends.with(asleep().id());
    let left: Vec<_> = runs::all().into_iter().filter(|it| it.session == session).collect();
    assert!(has(&left, id), "nobody knows whose it is");
    assert!(left.iter().all(runs::stop));
    assert!(!lives(id) && lives(mine));
}

/// What one Stop of a usual command takes with 300 more programs: as it was, when only the job was asked, and as it is. The
/// first number of each is the look alone, the second the whole Stop. Both in thousandths of a second, the middle of 21.
#[tokio::test]
#[ignore = "it measures"]
async fn what_a_stop_takes_with_300_programs_more() {
    let mut said = String::new();
    for alone in [30, 300] {
        let mut ends = Ends(vec![]);
        (alone..300).for_each(|_| _ = ends.with(other().id()));
        let ids = self::said(&alone.to_string(), None, alone);
        assert_eq!(ids.len(), alone);
        ids.into_iter().for_each(|id| _ = ends.with(id));
        let agent = (ROLE, "agent".to_owned());
        let mut was = plays(std::slice::from_ref(&agent)).await;
        let mut is = plays(&[agent, (runs::SESSION, uuid::Uuid::now_v7().to_string())]).await;
        // Until then nothing of them is kept, as they may be about to become another program.
        tokio::time::sleep(Duration::from_millis(2_500)).await;
        for (name, it) in [("the job alone", &mut was), ("with what is beside it", &mut is)] {
            let first = Instant::now();
            let keep = it.members().unwrap();
            let first = first.elapsed();
            let (mut looks, mut stops) = (vec![], vec![]);
            for _ in 0..21 {
                let id = starts(it, "usual", &mut ends).await;
                let began = Instant::now();
                assert!(has(&it.commands(&keep).unwrap(), id));
                looks.push(began.elapsed());
                let began = Instant::now();
                assert!(it.stop_commands(&keep).await);
                stops.push(began.elapsed());
            }
            let middle = |all: &mut Vec<Duration>| {
                all.sort();
                all[all.len() / 2].as_secs_f64() * 1e3
            };
            let (look, stop, count) = (middle(&mut looks), middle(&mut stops), runs::procs().len());
            let first = first.as_secs_f64() * 1e3;
            said +=
                &format!("{count} programs, {alone} alone, {name}: first {first:.2}, look {look:.2}, stop {stop:.2}\n");
        }
        for (name, it) in [("the job alone", was), ("with what is beside it", is)] {
            let began = Instant::now();
            it.tree.end();
            said += &format!("{alone} alone, {name}: its end {:.2}\n", began.elapsed().as_secs_f64() * 1e3);
        }
        // By hand: `taskkill` once for each would take a minute.
        let procs = runs::procs();
        procs.iter().filter(|it| ends.0.contains(&(it.id, Some(it.born)))).for_each(|it| runs::cut(&Ran::of(*it)));
    }
    // An ordinary program with a window is in the job.
    let mut ends = Ends(vec![]);
    for way in ["a Stop", "the end of the agent"] {
        let mut it = agent(uuid::Uuid::now_v7()).await;
        let keep = it.members().unwrap();
        let id = starts(&mut it, "ordinary", &mut ends).await;
        until("it never showed", || runs::windows().contains(&id)).await;
        let job = it.tree.members().unwrap().contains(&id);
        match way {
            "a Stop" => _ = it.stop_commands(&keep).await,
            _ => drop(it),
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        said += &format!("charmap with a window, in the job {job}, lives after {way}: {}\n", lives(id));
    }
    println!("{said}");
    if let Some(to) = env::var_os("NOVA_PICTURES") {
        fs::create_dir_all(&to).unwrap();
        fs::write(Path::new(&to).join("stop.txt"), said).unwrap();
    }
}
