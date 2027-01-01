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
        it.args(["--exact", "process::store::plays_an_agent_or_its_command", "--nocapture"]).env(ROLE, role);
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
        _ => println!("{}", asleep().id()),
    }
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
    let program = Program { path: env::current_exe().unwrap(), ..Program::default() };
    let args = ["--exact", "process::store::plays_an_agent_or_its_command", "--nocapture"].map(str::to_owned);
    let env = [(ROLE, "agent".to_owned()), (runs::SESSION, session.to_string())].map(|it| (it.0.to_owned(), it.1));
    let mut it = Process::start(&program, &args, &env::temp_dir(), &env).unwrap();
    assert_eq!(it.lines.recv().await.unwrap(), "ready");
    it
}

#[tokio::test]
async fn what_windows_says_of_them() {
    let Some(_) = winget() else { panic!("no winget") };
    let (session, mut ends) = (uuid::Uuid::now_v7(), Ends(vec![]));
    let mut it = agent(session).await;
    let mine = asleep();
    ends.with(mine.id());
    for how in ["itself", "stays", "goes"] {
        it.write(&how.into());
        let id = ends.with(it.lines.recv().await.unwrap().as_u64().unwrap() as u32);
        tokio::time::sleep(Duration::from_millis(1_000)).await;
        let at = Instant::now();
        let all = nova_first::seen();
        let took = at.elapsed();
        let its = all.iter().find(|it| it.id == id);
        let parent = its.map(|it| it.parent);
        println!(
            "FACT {how}: id {id} seen {} name {:?} parent {parent:?} there {} agent {:?} members {:?} born {:?} list {} in {took:?}",
            its.is_some(),
            its.map(|it| &it.name),
            all.iter().any(|it| Some(it.id) == parent),
            it.tree.program(),
            it.members(),
            runs::born(id),
            all.len(),
        );
        let at = Instant::now();
        println!("FACT {how}: says {:?} in {:?}", nova_first::told(id, runs::SESSION), at.elapsed());
    }
    println!("FACT mine says {:?}", nova_first::told(mine.id(), runs::SESSION));
    let all = nova_first::seen();
    let there = |id: u32| all.iter().any(|it| it.id == id);
    for it in all.iter().filter(|it| !there(it.parent)) {
        let at = Instant::now();
        let says = nova_first::told(it.id, "SystemRoot");
        println!("FACT without a parent: {} {} says {says:?} in {:?}", it.id, it.name, at.elapsed());
    }
    panic!("these are the facts");
}
