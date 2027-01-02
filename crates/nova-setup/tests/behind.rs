//! A new version where nobody sits: the engine alone changes over, and goes back when the new one does not answer. All in a
//! folder and a branch of the registry of its own, which are gone afterwards.
#![allow(clippy::unwrap_used)]

mod made;

use made::inside;
use nova_setup::{Home, Places, Trial};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    thread::sleep,
    time::{Duration, Instant},
};
use tempfile::TempDir;

struct Try {
    folder: PathBuf,
    home: Home,
    children: Vec<Child>,
    /// Whatever is started is in its group. It does nothing, and goes last.
    #[cfg(unix)]
    first: Child,
    _temp: TempDir,
}

impl Try {
    fn new() -> Self {
        let temp = tempfile::Builder::new().prefix("nova").tempdir().unwrap();
        let folder = temp.path().join(temp.path().file_name().unwrap());
        fs::create_dir_all(folder.join("Downloads")).unwrap();
        Self {
            home: Home::new(Places::in_folder(folder.clone())),
            folder,
            children: vec![],
            #[cfg(unix)]
            first: Command::new("/bin/cat").stdin(std::process::Stdio::piped()).process_group(0).spawn().unwrap(),
            _temp: temp,
        }
    }

    fn file(&self, says: &str) -> PathBuf {
        let mut bytes = fs::read(env!("CARGO_BIN_EXE_little-engine")).unwrap();
        bytes.extend(Trial::note(says));
        made::program(&self.folder.join("Downloads"), &format!("Nova {says}"), &bytes)
    }

    fn command(&self, program: &Path) -> Command {
        let mut command = Command::new(inside(program));
        command.env("NOVA_SETUP_TRY", &self.folder).env("NOVA_SETUP_SHOWS", "1500");
        #[cfg(unix)]
        command.process_group(self.first.id() as i32);
        command
    }

    fn open(&mut self, program: &Path) {
        let child = self.command(program).spawn().unwrap();
        self.children.push(child);
    }

    fn log(&self) -> String {
        fs::read_to_string(self.folder.join("log")).unwrap_or_default()
    }

    fn wait(&self, what: &str, is: impl Fn(&Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while !is(self) {
            assert!(Instant::now() < until, "{what} did not happen: {}\n{:?}", self.log(), self.home.now());
            sleep(Duration::from_millis(10));
        }
    }

    fn hears(&self, line: &str) {
        self.wait(line, |t| t.log().lines().any(|l| l == line));
    }

    fn close(&self) {
        fs::write(self.folder.join("close"), "").unwrap();
        self.wait("closing", |t| t.folder.join("closed").exists());
        fs::remove_file(self.folder.join("close")).unwrap();
        fs::remove_file(self.folder.join("closed")).unwrap();
    }

    fn counts(&self) -> String {
        self.home.now().unwrap().now.unwrap().version.to_string()
    }

    fn windows(&self) -> usize {
        self.log().lines().filter(|it| it.starts_with("window ")).count()
    }

    /// Which engine answers in the end, the last that said so.
    fn engine(&self) -> String {
        let lock = fs::File::options().write(true).open(self.folder.join("engine.lock")).unwrap();
        assert!(lock.try_lock().is_err(), "no engine runs: {}", self.log());
        self.log().lines().rfind(|it| it.starts_with("answers ")).unwrap().replace("answers ", "")
    }

    /// This version lies there and waits, as after it was fetched.
    fn waits(&self, version: &str) {
        let bytes = fs::read(inside(&self.file(version))).unwrap();
        let id = format!("{version}-00000002");
        let place = self.home.program(id.parse().unwrap());
        let made = made::program(place.parent().unwrap(), "Nova", &bytes);
        // On Linux the program there has another name than a file that one gets.
        if made != place {
            fs::rename(made, place).unwrap();
        }
        let file = self.home.places.root.join("now");
        let now = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("{now}ready {id}\n")).unwrap();
    }

    /// The version that ran before changes over. `stop`: cut off at this step.
    fn behind(&self, old: &Path, stop: Option<u32>) -> bool {
        let mut run = self.command(old);
        if let Some(stop) = stop {
            run.env("NOVA_SETUP_STOP", stop.to_string());
        }
        run.arg("behind").status().unwrap().success()
    }
}

impl Drop for Try {
    fn drop(&mut self) {
        let _ = fs::write(self.folder.join("close"), "");
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(unix)]
        {
            let _ = Command::new("/bin/kill").args(["-9", "--", &format!("-{}", self.first.id())]).status();
            let _ = self.first.wait();
        }
        #[cfg(windows)]
        {
            let words = format!(
                "Get-CimInstance Win32_Process -Filter \"ExecutablePath like '{}%'\" | ForEach-Object {{ Stop-Process -Force $_.ProcessId }}",
                self.folder.display().to_string().replace('\\', r"\\")
            );
            let _ = Command::new("powershell").args(["-NoProfile", "-Command", &words]).output();
            let branch = &self.home.places.branch;
            assert!(branch.starts_with(r"Software\nova-setup-try-"));
            let key = format!(r"HKCU\{}", branch.trim_end_matches('\\'));
            let _ = Command::new("reg").args(["delete", &key, "/f"]).output();
        }
    }
}

/// The computer where nobody sits: 0.1 ran well, its engine goes on without a window, and 0.2 was fetched.
fn nobody_sits_there(breaks: &str) -> (Try, PathBuf) {
    let mut t = Try::new();
    let file = t.file("0.1.0");
    t.open(&file);
    t.hears("settled 0.1");
    t.close();
    let old = t.home.program(t.home.now().unwrap().now.unwrap());
    fs::write(t.folder.join("breaks"), breaks).unwrap();
    let engine = t.command(&old).arg("host").spawn().unwrap();
    t.children.push(engine);
    t.hears("answers 0.1");
    t.waits("0.2.0");
    (t, old)
}

#[test]
fn without_a_window_the_engine_alone_changes_over_and_nothing_comes_up() {
    let (mut t, old) = nobody_sits_there("");
    assert!(t.behind(&old, None));
    assert_eq!((t.counts(), t.engine(), t.windows()), ("0.2".into(), "0.2".into(), 1), "{}", t.log());
    // Said again it does nothing.
    assert!(t.behind(&old, None));
    assert!(t.log().ends_with("behind Ok(Nothing)\n"), "{}", t.log());
    // Its first window is still watched, and it comes from the same door.
    let door = t.home.door();
    t.open(&door);
    t.hears("watched 0.2");
    t.hears("settled 0.2");
    assert_eq!(t.engine(), "0.2");
}

#[test]
fn without_a_window_an_engine_that_does_not_answer_gives_way_to_the_one_before() {
    for how in ["ends", "silent"] {
        let (mut t, old) = nobody_sits_there(&format!("0.2 {how}"));
        assert!(t.behind(&old, None));
        assert_eq!((t.counts(), t.engine(), t.windows()), ("0.1".into(), "0.1".into(), 1), "{how}: {}", t.log());
        let now = t.home.now().unwrap();
        assert!(now.ready.is_none() && now.bad.is_some_and(|it| it.version.to_string() == "0.2"), "{now:?}");
        // The next window says it.
        let door = t.home.door();
        t.open(&door);
        t.hears("said Nova 0.2 didn't open, so Nova went back to 0.1.");
    }
}

/// It opened no window there once, or the person said no to new versions. A press elsewhere changes neither.
#[test]
fn where_updates_are_off_nothing_changes_over() {
    let (t, old) = nobody_sits_there("");
    t.home.look_or_not(false).unwrap();
    assert!(t.behind(&old, None));
    assert_eq!((t.counts(), t.engine()), ("0.1".into(), "0.1".into()));
    assert!(!t.home.looks() && !t.log().contains("leaves"), "{}", t.log());
}

#[test]
fn one_that_cannot_open_the_work_disturbs_nobody_and_may_try_later() {
    let (t, old) = nobody_sits_there("0.2 reads");
    assert!(t.behind(&old, None));
    assert!(!t.log().contains("leaves") && t.log().contains("Unread"), "{}", t.log());
    assert_eq!((t.counts(), t.engine()), ("0.1".into(), "0.1".into()));
    fs::remove_file(t.folder.join("breaks")).unwrap();
    assert!(t.behind(&old, None));
    assert_eq!((t.counts(), t.engine()), ("0.2".into(), "0.2".into()), "{}", t.log());
}

#[test]
fn work_is_never_cut_off_and_a_window_that_opens_meanwhile_takes_it_over() {
    let (mut t, old) = nobody_sits_there("");
    fs::write(t.folder.join("works"), "").unwrap();
    let waits = t.command(&old).arg("behind").spawn().unwrap();
    t.children.push(waits);
    t.wait("the wish", |t| t.folder.join("room").exists());
    // The person comes back and opens Nova while it waits. It does not wait for the work, too.
    let door = t.home.door();
    t.open(&door);
    t.hears("window 0.2");
    assert!(!t.log().contains("leaves"), "{}", t.log());
    fs::remove_file(t.folder.join("works")).unwrap();
    t.hears("behind Ok(Window)");
    t.hears("settled 0.2");
    // Open already, it is asked at once.
    let next = t.home.program(t.home.now().unwrap().now.unwrap());
    t.waits("0.3.0");
    assert!(t.behind(&next, None));
    assert_eq!(t.log().matches("behind Ok(Window)").count(), 2, "{}", t.log());
}

/// Its window became new, the engine of before went on for its work, and then the window was closed.
#[test]
fn an_engine_that_stayed_behind_its_own_window_comes_after_it() {
    for breaks in ["", "0.2 ends"] {
        let (mut t, old) = nobody_sits_there(breaks);
        let door = t.home.door();
        t.open(&door);
        t.hears("settled 0.2");
        t.close();
        assert_eq!((t.counts(), t.engine()), ("0.2".into(), "0.1".into()));
        assert!(t.behind(&old, None));
        let good = if breaks.is_empty() { "0.2" } else { "0.1" };
        assert_eq!((t.counts(), t.engine(), t.windows()), ("0.2".into(), good.into(), 2), "{}", t.log());
        // Its window did open, so it is no bad one.
        assert!(t.home.now().unwrap().bad.is_none());
    }
}

/// Without power at each step. The old one counts, or the new one, and either can go on by itself.
#[test]
fn without_a_window_it_can_be_cut_off_at_each_step() {
    for breaks in ["", "0.2 ends"] {
        let good = if breaks.is_empty() { "0.2" } else { "0.1" };
        let mut cut = 0;
        for stop in 1.. {
            let (t, old) = nobody_sits_there(breaks);
            if t.behind(&old, Some(stop)) {
                break;
            }
            cut += 1;
            assert!(["0.1", good].contains(&&*t.counts()), "{stop}: {}", t.log());
            // Whoever starts it again: the one that counts.
            let now = t.home.program(t.home.now().unwrap().now.unwrap());
            assert!(t.behind(&now, None), "{stop}");
            assert_eq!(t.counts(), good, "{stop}: {}", t.log());
        }
        assert!(cut >= 2, "{cut}");
    }
}
