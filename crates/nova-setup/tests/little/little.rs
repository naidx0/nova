//! The way of the real program through this crate, with a line in `<try>/log` where the real one shows a window. It is
//! only ever started with `NOVA_SETUP_TRY`.

use nova_setup::{Engine, Fault, HANDED, Home, Only, Places, Source, Start, Trial, Version, bytes, get};
use std::{
    cell::RefCell,
    fs::{self, File, OpenOptions},
    io::Write,
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
    thread::sleep,
    time::Duration,
};

struct Lock(std::path::PathBuf, RefCell<Option<File>>);

impl Only for Lock {
    fn claim(&self) -> bool {
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(&self.0).expect("the lock");
        let mine = file.try_lock().is_ok();
        *self.1.borrow_mut() = mine.then_some(file);
        mine
    }
    fn release(&self) {
        self.1.borrow_mut().take();
    }
}

fn real(path: Option<&std::path::Path>) -> std::path::PathBuf {
    path.and_then(|it| fs::canonicalize(it).ok()).unwrap_or_default()
}

/// The engine of the small world. What runs holds a lock and says which program it is, and goes when another is wanted,
/// but not while something works.
struct Little(std::path::PathBuf);

impl Little {
    fn runs(&self) -> bool {
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(self.0.join("engine.lock"));
        lock.expect("the lock").try_lock().is_err()
    }
}

impl Engine for Little {
    fn window(&self) -> bool {
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(self.0.join("window.lock"));
        lock.expect("the lock").try_lock().is_err()
    }
    fn reads(&self, program: &Path) -> bool {
        Command::new(program).args(["host", "--check"]).status().is_ok_and(|it| it.success())
    }
    fn leaves(&self, program: &Path) -> bool {
        while self.runs() && !self.answers(program) {
            fs::write(self.0.join("room"), "").expect("the wish");
            sleep(Duration::from_millis(10));
        }
        true
    }
    fn starts(&self, program: &Path) -> std::io::Result<Child> {
        Command::new(program).arg("host").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    }
    fn answers(&self, program: &Path) -> bool {
        self.runs()
            && fs::read_to_string(self.0.join("engine")).is_ok_and(|it| it == real(Some(program)).to_string_lossy())
    }
}

/// `breaks` in the folder of the try says how one version fails as an engine: `0.2 ends`.
fn engine(folder: &Path, me: &Path, version: Version, check: bool, log: impl Fn(&str)) -> ExitCode {
    let breaks = fs::read_to_string(folder.join("breaks")).unwrap_or_default();
    let how = breaks.strip_prefix(&format!("{version} ")).unwrap_or_default();
    if check {
        return ExitCode::from(u8::from(how == "reads"));
    }
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(folder.join("engine.lock"));
    let lock = lock.expect("the lock");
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
        fs::write(folder.join("engine"), &*real(Some(me)).to_string_lossy()).expect("its name");
        log(&format!("answers {version}"));
    }
    while !folder.join("room").exists() || folder.join("works").exists() {
        sleep(Duration::from_millis(10));
    }
    log(&format!("leaves {version}"));
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let lean = std::env::var("MallocSpaceEfficient").ok();
    // SAFETY: nothing else runs yet. The real one does so too, and what it starts has to be told anew.
    unsafe { nova_first::heard() };
    assert!(Places::is_try());
    let me = std::env::current_exe().expect("me");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let home = Home::new(Places::here().expect("a place"));
    let folder = home.places.data.parent().expect("the try").to_path_buf();
    let log = |words: &str| {
        let mut log = OpenOptions::new().create(true).append(true).open(folder.join("log")).expect("the log");
        log.write_all(format!("{words}\n").as_bytes()).expect("the log");
    };
    if args.first().is_some_and(|a| a == "off") {
        let work = args.iter().any(|a| a == "--work");
        let keys = |at: &std::path::Path| {
            log(&format!("keys of {}", fs::read_to_string(at.join("nova.db")).unwrap_or_default()));
            Ok(())
        };
        home.off(work, keys).expect("off");
        return ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|a| a == "look") {
        let said = fs::read_to_string(folder.join("source")).expect("the source");
        let (from, key) = said.trim_end().split_once('\n').expect("two lines");
        let source = Source { from: from.into(), key: bytes(key).expect("a key") };
        log(&format!("looked {:?}", source.look(&home, &get, &|_| ())));
        return ExitCode::SUCCESS;
    }
    // What the real one gets ready before it is offered.
    let ready = me.with_extension("ready");
    if args.first().is_some_and(|a| a == "shaders") {
        // For the test that looks at what goes on meanwhile. Not for ever, should that one be gone.
        if let Some(at) = std::env::var_os("LITTLE_WAITS").map(std::path::PathBuf::from) {
            fs::write(at.join("began"), "").expect("began");
            (0..6_000).take_while(|_| !at.join("go").exists()).for_each(|_| sleep(Duration::from_millis(10)));
        }
        fs::write(ready, args.get(1).map_or("all".into(), |it| it.to_string_lossy().into_owned())).expect("ready");
        return ExitCode::SUCCESS;
    }
    if args.first().is_some_and(|a| a == "host") {
        let which =
            home.now().expect("now").now.filter(|id| real(Some(&me)).starts_with(real(home.program(*id).parent())));
        log(&format!("engine {} for {}", which.is_some(), args.get(1).is_some_and(|it| **it == *home.places.data)));
        let version = Trial::of(&me).map_or(Version(0, 1, 0), |it| it.version);
        return engine(&folder, &me, version, args.iter().any(|a| a == "--check"), log);
    }
    if args.first().is_some_and(|a| a == "behind") {
        let it = if args.iter().any(|a| a == "--asked") { home.clone().asked() } else { home.clone() };
        log(&format!("behind {:?}", it.behind(&Little(folder.clone())).map_err(|why| why.to_string())));
        return ExitCode::SUCCESS;
    }
    let Trial { version, fault } = Trial::of(&me).unwrap_or(Trial { version: Version(0, 1, 0), fault: None });
    let watched = home.is_watched(&me);
    let only = Lock(folder.join("window.lock"), RefCell::default());
    match home.begin(&me, version, &args, &only) {
        Ok(Start::Here) => log(&format!("lean {lean:?}")),
        Ok(Start::Gone) => {
            return if home.is_home(&me).unwrap_or(false) { ExitCode::from(HANDED) } else { ExitCode::SUCCESS };
        }
        Err(why) => {
            log(&format!("trouble {why}"));
            return ExitCode::FAILURE;
        }
    }
    if fault.is_some() {
        log(&format!("tries {version}"));
    }
    match fault {
        Some(Fault::Ends) => return ExitCode::FAILURE,
        Some(Fault::NoWindow) => sleep(Duration::from_secs(3600)),
        Some(Fault::Dies) | None => {}
    }
    if args.iter().any(|a| a == "--tray") {
        home.stands(&me).expect("stands");
        log(&format!("tray {version}"));
        while !folder.join("close").exists() {
            sleep(Duration::from_millis(10));
        }
        fs::write(folder.join("closed"), "").expect("closed");
        return ExitCode::SUCCESS;
    }
    if watched {
        log(&format!("watched {version}"));
    }
    log(&format!("window {version}"));
    if let Some(words) = home.said() {
        log(&format!("said {words}"));
    }
    home.shown(&me).expect("shown");
    log(&format!("settled {version}"));
    let mine = home.now().expect("now").now;
    while !folder.join("close").exists() {
        sleep(Duration::from_millis(10));
        if home.now().is_ok_and(|now| now.now != mine) {
            only.release();
            log(&format!("changes {version}"));
            if home.start(&me, &args, &only).expect("start") == Start::Here {
                only.release();
                home.open(&args).expect("open");
            }
            return ExitCode::SUCCESS;
        }
    }
    fs::write(folder.join("closed"), "").expect("closed");
    ExitCode::SUCCESS
}
