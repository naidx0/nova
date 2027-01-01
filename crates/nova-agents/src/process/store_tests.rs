//! Windows puts a program of its Store into a job of its own and not into that of whoever starts it. `winget` is one that
//! GitHub's Windows has too. It begins asleep here, so that it stays.
use super::*;
use std::os::windows::process::CommandExt;
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

const ROLE: &str = "NOVA_STORE_ROLE";

fn winget() -> Option<PathBuf> {
    let it = PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Microsoft/WindowsApps/winget.exe");
    fs::symlink_metadata(&it).is_ok().then_some(it)
}

fn asleep() -> std::process::Child {
    let mut it = std::process::Command::new(winget().unwrap());
    it.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    it.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap()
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
    let helper = starts(&mut it, "goes", &mut ends).await;
    let named: Vec<_> = it.commands(&keep).unwrap();
    assert!(has(&named, helper) && !under.iter().any(|id| has(&named, *id)), "{named:?}");
    assert!(it.stop_commands(&keep).await);
    until("what has no window lives on", || !lives(helper)).await;
    assert_eq!(under.map(lives), [true; 3], "a Stop ended it");
    drop(it);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(under.map(lives), [true; 3], "the end of the agent ended it");
    let left = ends.with(said("goes", Some(session), 1)[0]);
    let all: Vec<_> = runs::all().into_iter().filter(|it| it.session == session).collect();
    assert!(has(&all, left) && !under.iter().any(|id| has(&all, *id)), "{all:?}");
    assert!(all.iter().all(runs::stop));
    assert_eq!((under.map(lives), lives(left)), ([true; 3], false), "the next engine ended it");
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

/// The other way: one of the Store that already runs gets a job of ours that is new and empty. And what becomes of a window
/// that it opened when Nova is killed before anybody has seen that.
#[test]
fn another_way_with_a_job_of_its_own_for_each() {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::{JobObjects::*, Threading::*};
    let job = |kill: bool| unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = if kill { JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE } else { 0 };
        let size = size_of_val(&limits) as u32;
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size,
        );
        job
    };
    let mut said = String::new();
    for (name, asleep_first, wait) in [("asleep", true, 50), ("running", false, 30), ("running", false, 150)] {
        let mut it = if asleep_first {
            asleep()
        } else {
            let mut it = std::process::Command::new(winget().unwrap());
            it.args(["source", "update"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            it.creation_flags(CREATE_NO_WINDOW).spawn().unwrap()
        };
        std::thread::sleep(Duration::from_millis(wait));
        let job = job(true);
        let took = unsafe { AssignProcessToJobObject(job.as_raw_handle(), it.as_raw_handle()) };
        let why = std::io::Error::last_os_error();
        let before = it.try_wait().unwrap();
        drop(job);
        std::thread::sleep(Duration::from_millis(200));
        let after = it.try_wait().unwrap();
        said += &format!(
            "\n{name} {wait} ms: assigned {took} ({why}), before {before:?}, once the job is closed {after:?}"
        );
        _ = it.kill();
    }
    // `cmd` stands for a PowerShell of the Store in such a job, and it opens a window.
    let held = job(true);
    let mut it = std::process::Command::new("cmd");
    it.args(["/c", "charmap"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut it = it.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap();
    let took = unsafe { AssignProcessToJobObject(held.as_raw_handle(), it.as_raw_handle()) };
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtResumeProcess(it: *mut core::ffi::c_void) -> i32;
    }
    unsafe { NtResumeProcess(it.as_raw_handle()) };
    let mut window = None;
    for _ in 0..200 {
        let procs = runs::procs();
        window = procs.iter().find(|one| one.parent == it.id() && runs::windows().contains(&one.id)).map(|it| it.id);
        if window.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(held);
    std::thread::sleep(Duration::from_millis(300));
    said += &format!("\nassigned {took}, its window {window:?} lives once the job is closed: {:?}", window.map(lives));
    _ = it.kill();
    window.into_iter().filter(|id| lives(*id)).for_each(|id| {
        _ = std::process::Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
    });
    panic!("these are the facts:{said}");
}
