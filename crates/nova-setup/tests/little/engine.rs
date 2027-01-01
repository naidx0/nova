//! `little-nova` with an engine: what runs holds a lock and says which program it is, and goes when another one is wanted,
//! but not while something works. `behind` changes it over where nobody sits. The rest is that of `little.rs`.

#[path = "little.rs"]
mod little;

use nova_setup::{Engine, Home, Places, Trial, Version};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    thread::sleep,
    time::Duration,
};

const SOON: Duration = Duration::from_millis(10);

fn lock(folder: &Path, name: &str) -> File {
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(folder.join(name));
    lock.expect("the lock")
}

/// The version that this program is, by the folder in which it lies.
fn which(program: &Path) -> String {
    let below = program.iter().skip_while(|it| *it != "versions").nth(1);
    below.unwrap_or(program.as_os_str()).to_string_lossy().into_owned()
}

fn log(folder: &Path, words: &str) {
    let mut log = OpenOptions::new().create(true).append(true).open(folder.join("log")).expect("the log");
    log.write_all(format!("{words}\n").as_bytes()).expect("the log");
}

struct Little(PathBuf);

impl Little {
    fn runs(&self) -> bool {
        lock(&self.0, "engine.lock").try_lock().is_err()
    }
}

impl Engine for Little {
    fn window(&self) -> bool {
        lock(&self.0, "window.lock").try_lock().is_err()
    }
    fn reads(&self, program: &Path) -> bool {
        Command::new(program).args(["host", "--check"]).status().is_ok_and(|it| it.success())
    }
    fn leaves(&self, program: &Path) -> bool {
        while self.runs() && !self.answers(program) {
            fs::write(self.0.join("room"), "").expect("the wish");
            sleep(SOON);
        }
        true
    }
    fn starts(&self, program: &Path) -> io::Result<Child> {
        Command::new(program).arg("host").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    }
    fn answers(&self, program: &Path) -> bool {
        self.runs() && fs::read_to_string(self.0.join("engine")).is_ok_and(|it| it == which(program))
    }
}

/// `breaks` in the folder of the try says how one version fails as an engine: `0.2 ends`.
fn engine(folder: &Path, me: &Path, version: Version, check: bool) -> ExitCode {
    let breaks = fs::read_to_string(folder.join("breaks")).unwrap_or_default();
    let how = breaks.strip_prefix(&format!("{version} ")).unwrap_or_default();
    if check {
        return ExitCode::from(u8::from(how == "reads"));
    }
    let lock = lock(folder, "engine.lock");
    // Whoever only looked has it for a moment, too.
    let mine = (0..50).any(|_| {
        lock.try_lock().is_ok() || {
            sleep(Duration::from_millis(2));
            false
        }
    });
    if !mine || how == "ends" {
        return ExitCode::FAILURE;
    }
    let _ = fs::remove_file(folder.join("room"));
    if how != "silent" {
        fs::write(folder.join("engine"), which(me)).expect("its name");
        log(folder, &format!("answers {version}"));
    }
    while !folder.join("room").exists() || folder.join("works").exists() {
        sleep(SOON);
    }
    log(folder, &format!("leaves {version}"));
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some(word @ ("host" | "behind")) = args.first().map(String::as_str) else { return little::main() };
    // SAFETY: nothing else runs yet.
    unsafe { nova_first::heard() };
    assert!(Places::is_try());
    let me = std::env::current_exe().expect("me");
    let home = Home::new(Places::here().expect("a place"));
    let folder = home.places.data.parent().expect("the try").to_path_buf();
    if word == "host" {
        let version = Trial::of(&me).map_or(Version(0, 1, 0), |it| it.version);
        return engine(&folder, &me, version, args.iter().any(|a| a == "--check"));
    }
    log(&folder, &format!("behind {:?}", home.behind(&Little(folder.clone())).map_err(|why| why.to_string())));
    ExitCode::SUCCESS
}
