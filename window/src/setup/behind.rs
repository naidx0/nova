//! The newest version when the person asks for it from another computer of theirs. No window may be open here, so a program of
//! its own does it, started by the engine, which goes in the middle of it. That one hears a line of JSON for each step.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use nova_link::{Local, Out, Road};
use nova_model::{HowNew, MakeRoom, Stays};
use nova_setup::{Behind, Home, No, Places, get};
use tokio::time::timeout;

use super::one::One;
use super::{engine, place};

pub const BEHIND: &str = "behind";
const ASKED: &str = "--asked";
/// To open a copy of the work. A new program is also looked through by the system the first time that it runs.
const READS: Duration = Duration::from_secs(120);
const ANSWERS: Duration = Duration::from_secs(2);

/// What an engine starts for it, when this program lies in its place.
pub fn brings() -> Option<nova_host::Brings> {
    let me = std::env::current_exe().ok()?;
    let home = Home::new(place::settles(&[]).then(Places::here).flatten()?);
    home.is_home(&me).unwrap_or(false).then_some(program as nova_host::Brings)
}

fn program(folder: &Path, asked: bool) -> Command {
    let mut run = Command::new(std::env::current_exe().unwrap_or_default());
    run.arg(BEHIND).arg(folder).args(asked.then_some(ASKED));
    run
}

/// The engine that heard it can be gone, and then nobody hears it.
fn say(far: &HowNew) {
    let mut out = io::stdout().lock();
    let _ = serde_json::to_string(far).map(|it| writeln!(out, "{it}").and_then(|()| out.flush()));
}

pub fn run(args: &[String]) -> ExitCode {
    let folder = args.first().map(PathBuf::from).unwrap_or_default();
    let home = Places::here().map(Home::new).filter(|home| home.places.data == folder);
    say(&home.map_or(HowNew::Cannot, |home| {
        if args.iter().any(|a| a == ASKED) { comes(&home.asked()) } else { stands(&home) }
    }));
    ExitCode::SUCCESS
}

fn stands(home: &Home) -> HowNew {
    home.is_bad().map_or(HowNew::Rests, |it| HowNew::Bad { version: it.whole() })
}

fn comes(home: &Home) -> HowNew {
    let Some(source) = place::source(home) else { return HowNew::Cannot };
    say(&HowNew::Looks);
    let here = |version: nova_setup::Version, percent| say(&HowNew::Getting { version: version.whole(), percent });
    // Somebody waits, so it comes as fast as it can.
    let found = source.watch(home, &get, &|_| (), &here);
    let version = match found {
        Ok(Some(version)) => version.whole(),
        Ok(None) | Err(No::Older(_)) => return HowNew::Newest,
        // One that lies here already needs nobody any more.
        Err(why) => match home
            .now()
            .ok()
            .and_then(|now| now.ready.filter(|it| now.now.is_none_or(|now| now.version < it.version)))
        {
            Some(ready) => ready.version.whole(),
            None if matches!(why, No::Away(_)) => return HowNew::Away,
            None if matches!(why, No::Full) => return HowNew::NoRoom,
            None => return HowNew::Refused { why: why.to_string() },
        },
    };
    let real = Real { folder: home.places.data.clone(), version: version.clone() };
    match home.behind(&real) {
        Ok(Behind::New(_)) => HowNew::Newest,
        Ok(Behind::Window) => HowNew::Opens { version },
        Ok(Behind::Unread(_)) => HowNew::Unread { version },
        Ok(Behind::Back(_)) => HowNew::Bad { version },
        Ok(Behind::Nothing) => HowNew::Refused { why: "Nova there made no room for it".into() },
        Err(why) => HowNew::Refused { why: why.to_string() },
    }
}

struct Real {
    folder: PathBuf,
    version: String,
}

impl nova_setup::Engine for Real {
    fn window(&self) -> bool {
        One::of(&self.folder, &[]).is_there()
    }

    fn reads(&self, program: &Path) -> bool {
        let mut run = Command::new(program);
        run.arg("host").arg(&self.folder).arg(nova_host::CHECK);
        run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // Without a console on Windows.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut run, 0x0800_0000);
        let Ok(mut child) = nova_first::alone(|| run.spawn()) else { return false };
        let until = Instant::now() + READS;
        while Instant::now() < until {
            if let Ok(Some(how)) = child.try_wait() {
                return how.success();
            }
            sleep(Duration::from_millis(20));
        }
        let _ = child.kill().and_then(|()| child.wait());
        false
    }

    fn leaves(&self, program: &Path) -> bool {
        say(&HowNew::Waits { version: self.version.clone(), sessions: vec![], terminals: 0 });
        let left = engine::leaves(&self.folder, program, || self.window());
        if left {
            say(&HowNew::Changes { version: self.version.clone() });
        }
        left
    }

    fn starts(&self, program: &Path) -> io::Result<Child> {
        crate::engine::begins(program, &self.folder, false)
    }

    fn answers(&self, program: &Path) -> bool {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return false };
        let asks = async {
            let stream = Local::of(&self.folder).ok()?.dial().await.ok()?;
            let (mut ear, line, send) = nova_link::open(stream);
            let ask = MakeRoom { program: program.display().to_string(), now: false, idle: false };
            line.send(Out::words(&ask).ok()?);
            tokio::select! {
                heard = ear.next::<Stays>() => heard.ok(),
                _ = send => None,
            }
        };
        runtime.block_on(async { timeout(ANSWERS, asks).await }).is_ok_and(|heard| heard == Some(Stays::Same))
    }
}
