//! The engine: its program, the way to it, and the talk with it. Nothing here knows what the words mean.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nova_link::{Later, Local, Road, Stream, WindowSender, connect_window};
use nova_model::{Down, HostId, Up};
use tokio::runtime::Builder;
use tokio::time::sleep;

/// How long an engine that was just started may take before it answers.
const STARTS: Duration = Duration::from_secs(5);
/// One that ends right away is not started again and again.
const AGAIN: Duration = Duration::from_secs(10);

/// The folders for which this program began an engine, and when. The large and the small window ask in the same moment, and
/// one is enough for both.
static BEGUN: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(vec![]);

/// The way to the engine of a folder. Starts one when nobody is there.
pub struct Engine {
    local: Local,
    folder: PathBuf,
    /// What to start. Nothing in tests that bring their own.
    program: Option<PathBuf>,
    pretend: bool,
}

impl Engine {
    pub fn of(folder: &Path, program: Option<PathBuf>, pretend: bool) -> io::Result<Self> {
        Ok(Self { local: Local::of(folder)?, folder: folder.into(), program, pretend })
    }

    /// Until when to wait for it, also for one that another window just began. Nothing when there is none to wait for.
    fn start(&self) -> io::Result<Option<Instant>> {
        let Some(program) = &self.program else { return Ok(None) };
        let mut begun = BEGUN.lock().unwrap_or_else(|e| e.into_inner());
        begun.retain(|(_, at)| at.elapsed() < AGAIN);
        if let Some((_, at)) = begun.iter().find(|it| it.0 == self.folder) {
            return Ok(Some(*at + STARTS).filter(|until| Instant::now() < *until));
        }
<<<<<<< the-base
        let now = Instant::now();
        begun.push((self.folder.clone(), now));
        let log = self.folder.join("engine.log");
        // The one before may have ended by itself, and only its last words say why.
        _ = std::fs::rename(&log, self.folder.join("engine.before.log"));
        let log = std::fs::File::create(log)?;
        let mut engine = Command::new(program);
        engine
            .arg("host")
            .arg(&self.folder)
            .args(self.pretend.then_some("--pretend"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            engine.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut engine, 0);
        nova_first::alone(|| nova_first::lean(&mut engine).spawn()).map(|_| Some(now + STARTS))
||||||| ffdb144dc2
        *started = Some(Instant::now());
        let log = std::fs::File::create(self.folder.join("engine.log"))?;
        let mut engine = Command::new(program);
        engine
            .arg("host")
            .arg(&self.folder)
            .args(self.pretend.then_some("--pretend"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            engine.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut engine, 0);
        nova_first::alone(|| nova_first::lean(&mut engine).spawn()).map(|_| true)
=======
        *started = Some(Instant::now());
        begins(program, &self.folder, self.pretend).map(|_| true)
>>>>>>> as-it-was
    }
}

/// An engine that lives on without whoever started it.
pub fn begins(program: &Path, folder: &Path, pretend: bool) -> io::Result<std::process::Child> {
    let log = std::fs::File::create(folder.join("engine.log"))?;
    let mut engine = Command::new(program);
    engine
        .arg("host")
        .arg(folder)
        .args(pretend.then_some("--pretend"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        engine.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut engine, 0);
    nova_first::alone(|| nova_first::lean(&mut engine).spawn())
}

impl Road for Engine {
    fn dial(&self) -> Later<'_, io::Result<Box<dyn Stream>>> {
        Box::pin(async {
            let nobody = match self.local.dial().await {
                Err(nobody) => nobody,
                there => return there,
            };
            let Some(until) = self.start()? else { return Err(nobody) };
            loop {
                sleep(Duration::from_millis(20)).await;
                let there = self.local.dial().await;
                if there.is_ok() || Instant::now() > until {
                    return there;
                }
            }
        })
    }
}

/// Gets everything that comes, at once, and what came with it. `flow` makes words that stream even.
pub type Hears = Box<dyn Fn(Arc<tokio::sync::Notify>, Vec<Down>) + Send>;

/// The talk with one engine, on a thread of its own.
pub struct Talk {
    up: WindowSender,
    pub wake: Arc<tokio::sync::Notify>,
    ear: JoinHandle<()>,
}

impl Talk {
    pub fn start(road: impl Road, hear: Hears) -> io::Result<Self> {
        Self::start_as("window", road, hear)
    }

    pub fn start_as(name: &str, road: impl Road, hear: Hears) -> io::Result<Self> {
        let runtime =
            Builder::new_multi_thread().worker_threads(1).on_thread_start(nova_first::brings).enable_all().build()?;
        let wake = Arc::default();
        let (up, mut down) = {
            let _here = runtime.enter();
            connect_window(road, name, Arc::clone(&wake))
        };
        let link = Arc::clone(&wake);
        let ear = std::thread::spawn(move || {
            nova_first::brings();
            runtime.block_on(async {
                let mut all = vec![];
                while down.recv_many(&mut all, 256).await > 0 {
                    hear(Arc::clone(&link), std::mem::take(&mut all));
                }
            });
        });
        Ok(Self { up, wake, ear })
    }

    pub fn say(&self, host: Option<HostId>, up: Up) {
        self.up.say(host, up);
    }

    pub fn welcomed(&mut self) -> bool {
        self.up.welcomed()
    }

    /// Says goodbye once everything that was said has its answer.
    pub fn leave(self) {
        drop(self.up);
        let _ = self.ear.join();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// The large and the small window of one program ask in the same moment, on a computer where nothing runs yet. The engine
    /// is a real one that comes a moment after it was begun.
    #[test]
    fn two_windows_of_one_program_begin_one_engine_and_both_reach_it() {
        let data = tempfile::tempdir().unwrap();
        let (program, begun) = (data.path().join("begins"), data.path().join("begun"));
        std::fs::write(&program, "#!/bin/sh\necho one >> \"$2/begun\"\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let of = || Engine::of(data.path(), Some(program.clone()), true).unwrap();
        let (large, small) = (of(), of());
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let (large, small) = runtime.block_on(async {
            let comes = async {
                while !begun.exists() {
                    sleep(Duration::from_millis(5)).await;
                }
                sleep(Duration::from_millis(300)).await;
                crate::tests::engine(&data);
            };
            let (large, small, ()) = tokio::join!(large.dial(), small.dial(), comes);
            (large.map(drop), small.map(drop))
        });
        assert_eq!((large.is_ok(), small.is_ok()), (true, true), "{large:?} {small:?}");
        assert_eq!(std::fs::read_to_string(&begun).unwrap(), "one\n");
    }

    /// An engine that ended by itself is there again within a second, and what it said last is the only trace of why.
    #[test]
    fn what_the_engine_before_said_last_is_kept() {
        let data = tempfile::tempdir().unwrap();
        let said = |name: &str| std::fs::read_to_string(data.path().join(name)).unwrap_or_default();
        std::fs::write(data.path().join("engine.log"), "why it ended\n").unwrap();
        let engine = Engine::of(data.path(), Some("/usr/bin/true".into()), true).unwrap();
        assert!(engine.start().unwrap().is_some());
        assert_eq!((said("engine.before.log").as_str(), said("engine.log").as_str()), ("why it ended\n", ""));
    }
}
