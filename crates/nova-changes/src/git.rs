//! Git's own program (and `gh`), run for one repository. Nothing here knows what it is asked for.

use crate::settings::{self, Folder};
use nova_model::{No, NoCode, files};
use std::{
    collections::BTreeSet,
    env,
    ffi::{OsStr, OsString},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::Duration,
};

pub type Result<T> = std::result::Result<T, No>;

pub fn no<T>(code: NoCode, words: impl Into<String>) -> Result<T> {
    Err(No { code, words: words.into() })
}

/// More than anybody reads, and less than what fills the memory.
const MOST: u64 = 512 << 20;

/// What would make git look at another repository, or answer in another form, when Nova itself was started by git.
const NOT_OURS: [&str; 12] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_EXTERNAL_DIFF",
    "GIT_DIFF_OPTS",
    "GIT_LITERAL_PATHSPECS",
    "GIT_CONFIG_PARAMETERS",
];

/// Settings for one call, before all others. Said this way they also count for a git that `gh` starts.
const SETTINGS: &str = "GIT_CONFIG_PARAMETERS";

/// Whose programs may run.
#[derive(Clone)]
enum Runs {
    /// The person's alone. With a folder also those that its own settings name are known, and closed.
    Theirs(Option<Arc<Folder>>),
    /// What the folder names too: they pressed for just this.
    Pressed(Option<Arc<Folder>>),
    /// It is no git, or says only what is set.
    All,
}

#[derive(Clone)]
pub struct Program {
    pub path: PathBuf,
    pub folder: PathBuf,
    pub env: Vec<(&'static str, OsString)>,
    /// What comes before the arguments of each call.
    pub first: Vec<String>,
    /// Somebody wants no more of it: it is ended with all it started.
    pub stops: Option<Arc<AtomicBool>>,
    /// Hears each piece of what it complains of as it comes. How far it is stands there too.
    pub hears: Option<Arc<dyn Fn(&[u8]) + Send + Sync>>,
    runs: Runs,
    /// A line for `cmd`, which reads it as it stands: the usual quotes around an argument are none for it.
    #[cfg(windows)]
    line: Option<String>,
}

pub struct Said {
    pub status: ExitStatus,
    pub out: Vec<u8>,
    pub err: String,
}

impl Program {
    pub fn new(path: PathBuf, folder: &Path) -> Self {
        Self {
            path,
            folder: folder.into(),
            env: vec![],
            first: vec![],
            stops: None,
            hears: None,
            runs: Runs::Theirs(None),
            #[cfg(windows)]
            line: None,
        }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
        self.env.push((name, value.into()));
        self
    }

    /// Nothing that the settings of this folder name runs from now on.
    pub fn closes(self, dir: &Path, common: PathBuf) -> Self {
        let bare = Self { runs: Runs::All, env: vec![], ..self.clone() };
        Self { runs: Runs::Theirs(Some(Arc::new(Folder::new(bare, dir, common)))), ..self }
    }

    /// The person pressed for this one call: the folder's hooks, filters and ways to a server count as in a terminal.
    pub fn pressed(&self) -> Self {
        let folder = if let Runs::Theirs(it) | Runs::Pressed(it) = &self.runs { it.clone() } else { None };
        Self { runs: Runs::Pressed(folder), ..self.clone() }
    }

    /// Filters that the folder names and that do nothing here.
    pub fn closed(&self) -> Result<BTreeSet<String>> {
        let Runs::Theirs(Some(it)) = &self.runs else { return Ok(BTreeSet::new()) };
        Ok(it.now()?.closed.clone())
    }

    /// What is set for this folder, asked anew when one of its files is another. None: it is no repository.
    pub fn settings(&self) -> Result<Option<Arc<settings::Known>>> {
        let (Runs::Theirs(it) | Runs::Pressed(it)) = &self.runs else { return Ok(None) };
        it.as_ref().map(|it| it.now()).transpose()
    }

    /// The shell of this system, which is to do this line. The person said yes to it, so git is as they have it there.
    pub fn shell(line: &str, folder: &Path) -> Self {
        #[cfg(windows)]
        return Self {
            line: Some(format!("/d /s /c \"{line}\"")),
            runs: Runs::All,
            ..Self::new("cmd.exe".into(), folder)
        };
        #[cfg(not(windows))]
        return Self { first: vec!["-c".into(), line.into()], runs: Runs::All, ..Self::new("/bin/sh".into(), folder) };
    }

    fn command(&self, args: &[&OsStr]) -> Result<Command> {
        // Git goes there by itself, and Windows signs the person in at whatever computer that is.
        let top = self.folder.ancestors().find(|it| files::has_git(it));
        if !matches!(self.runs, Runs::All) && top.is_some_and(|it| files::git_dir(it).is_err()) {
            return no(
                NoCode::Forbidden,
                "Git keeps what it knows of this folder on another computer, and Nova does not go there.",
            );
        }
        let mut command = Command::new(&self.path);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.args(&self.first).args(args).current_dir(&self.folder);
        #[cfg(windows)]
        self.line.iter().for_each(|line| _ = std::os::windows::process::CommandExt::raw_arg(&mut command, line));
        NOT_OURS.iter().for_each(|name| _ = command.env_remove(name));
        if let Ok(path) = env::join_paths(folders()) {
            command.env("PATH", path);
        }
        // Nobody sits in front of it.
        command.env("GIT_TERMINAL_PROMPT", "0").env("GH_PROMPT_DISABLED", "1").env("GIT_OPTIONAL_LOCKS", "0");
        match &self.runs {
            // A piece that is missing stays so: git would fetch it by itself, with a program that the folder names.
            Runs::Theirs(folder) => {
                let known = folder.as_ref().map(|it| it.now()).transpose()?;
                command.env("GIT_ALLOW_PROTOCOL", "none").env(SETTINGS, settings::given(known.as_deref(), false));
            }
            Runs::Pressed(folder) => {
                let known = folder.as_ref().map(|it| it.now()).transpose()?;
                command.env(SETTINGS, settings::given(known.as_deref(), true));
            }
            Runs::All => {}
        }
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        Ok(command)
    }

    /// Runs to the end, or is ended with all it started when it takes longer than `limit`.
    pub fn say(&self, args: &[impl AsRef<OsStr>], input: &[u8], limit: Duration) -> Result<Said> {
        let began = std::time::Instant::now();
        let stopped = || self.stops.as_ref().is_some_and(|it| it.load(SeqCst));
        let left = || if stopped() { Duration::ZERO } else { limit.saturating_sub(began.elapsed()) };
        let args: Vec<&OsStr> = args.iter().map(AsRef::as_ref).collect();
        let name = self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let failed = |e: std::io::Error| No { code: NoCode::Failed, words: format!("{name} could not run: {e}") };
        let mut command = self.command(&args)?;
        let mut child = nova_first::alone(|| command.spawn()).map_err(failed)?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let over = Arc::new(AtomicBool::new(false));
        let (out, err) = (told(stdout, &over, None), told(stderr, &over, self.hears.clone()));
        let input = input.to_vec();
        thread::spawn(move || {
            // It may end without reading all of it.
            let _ = stdin.map(|mut pipe| pipe.write_all(&input));
        });
        let out = loop {
            match out.recv_timeout(left().min(LOOKS)) {
                Ok(all) => break Some(all),
                Err(_) if left().is_zero() => break None,
                Err(_) => over.store(child.try_wait().map_err(failed)?.is_some(), SeqCst),
            }
        };
        if let Some(out) = out {
            loop {
                if let Some(status) = child.try_wait().map_err(failed)? {
                    over.store(true, SeqCst);
                    let err = err.recv_timeout(left().min(Duration::from_secs(1))).unwrap_or_default();
                    return Ok(Said { status, out, err: String::from_utf8_lossy(&err).into_owned() });
                }
                if left().is_zero() {
                    break;
                }
                thread::sleep(left().min(Duration::from_millis(2)));
            }
        }
        end(&mut child);
        if stopped() {
            return no(NoCode::Late, "It was stopped.");
        }
        no(NoCode::Failed, format!("{name} took too long, so Nova ended it."))
    }

    /// What it says when all went well, else its complaint.
    pub fn run(&self, args: &[impl AsRef<OsStr>], input: &[u8]) -> Result<Vec<u8>> {
        let said = self.say(args, input, Duration::from_secs(120))?;
        if said.status.success() { Ok(said.out) } else { no(NoCode::Failed, complaint(&said.err)) }
    }

    /// The name of what git wrote for these bytes.
    pub fn name(&self, args: &[&str], input: &[u8]) -> Result<String> {
        self.run(args, input).map(|out| String::from_utf8_lossy(out.trim_ascii()).into_owned())
    }

    /// One line of words.
    pub fn word(&self, args: &[&str]) -> Result<String> {
        let out = self.run(args, b"")?;
        Ok(String::from_utf8_lossy(&out).trim_end_matches(['\n', '\r']).to_owned())
    }
}

/// A git that stays, and says one line for each that it is asked. Its folder is the project, which nobody can rename or take away
/// on Windows meanwhile. So it is over some seconds after the last question, and when this is dropped, before that returns.
pub struct Talk {
    asks: Option<mpsc::Sender<(String, mpsc::Sender<String>)>>,
    runs: Option<thread::JoinHandle<()>>,
    child: Arc<Mutex<Child>>,
}

impl Talk {
    /// `stays`: so long one waits for the next question.
    pub fn begins(program: &Program, args: &[&str], stays: Duration) -> Result<Self> {
        let args: Vec<&OsStr> = args.iter().map(AsRef::as_ref).collect();
        let failed = |e: std::io::Error| No { code: NoCode::Failed, words: format!("git could not run: {e}") };
        let mut command = program.command(&args)?;
        command.stderr(Stdio::null());
        let mut child = nova_first::alone(|| command.spawn()).map_err(failed)?;
        let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
            end(&mut child);
            return no(NoCode::Failed, "git could not run.");
        };
        let child = Arc::new(Mutex::new(child));
        let ((asks, asked), ends) = (mpsc::channel::<(String, mpsc::Sender<String>)>(), child.clone());
        let runs = thread::spawn(move || {
            let mut from = BufReader::new(from);
            while let Ok((ask, tell)) = asked.recv_timeout(stays) {
                let mut line = String::new();
                let mut say = || to.write_all(ask.as_bytes()).and_then(|()| to.flush());
                if say().and_then(|()| from.read_line(&mut line)).is_err() || !line.ends_with('\n') {
                    break;
                }
                _ = tell.send(line);
            }
            // It ends when nothing more can come.
            drop((to, from));
            for _ in 0..500 {
                if !matches!(ends.lock().unwrap_or_else(PoisonError::into_inner).try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(1));
            }
            end(&mut ends.lock().unwrap_or_else(PoisonError::into_inner));
        });
        Ok(Self { asks: Some(asks), runs: Some(runs), child })
    }

    /// It rested, or could not answer.
    pub fn over(&self) -> bool {
        self.runs.as_ref().is_none_or(thread::JoinHandle::is_finished)
    }

    /// Its answer. None: it could not, and is over.
    pub fn ask(&self, line: &str) -> Option<String> {
        let (tell, told) = mpsc::channel();
        self.asks.as_ref()?.send((format!("{line}\n"), tell)).ok()?;
        match told.recv_timeout(Duration::from_secs(120)) {
            Ok(it) => Some(it.trim_end().to_owned()),
            Err(e) => {
                if e == mpsc::RecvTimeoutError::Timeout {
                    end(&mut self.child.lock().unwrap_or_else(PoisonError::into_inner));
                }
                None
            }
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.asks = None;
        _ = self.runs.take().map(thread::JoinHandle::join);
    }
}

/// So often it is looked whether a program has ended that says nothing more.
const LOOKS: Duration = Duration::from_millis(20);

#[cfg(unix)]
use std::os::fd::AsFd as Pipe;
#[cfg(windows)]
use std::os::windows::io::AsHandle as Pipe;

/// All that a program says here, once it has said it.
fn told(
    pipe: Option<impl Read + Pipe + Send + 'static>,
    over: &Arc<AtomicBool>,
    hears: Option<Arc<dyn Fn(&[u8]) + Send + Sync>>,
) -> mpsc::Receiver<Vec<u8>> {
    let (tell, told) = mpsc::channel();
    let over = over.clone();
    let hears = move |some: &[u8]| hears.iter().for_each(|it| it(some));
    thread::spawn(move || tell.send(pipe.map_or_else(Vec::new, |pipe| all_of(pipe, &over, hears))));
    told
}

/// To the end of the pipe. Another program can hold that open for as long as it runs: one that git leaves behind, or any that got
/// it by chance (`nova_first::alone`). So it is also the end when git is over and nothing more lies in there.
#[cfg(unix)]
fn all_of(mut pipe: impl Read + Pipe, over: &AtomicBool, hears: impl Fn(&[u8])) -> Vec<u8> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let (mut all, mut some) = (vec![], vec![0; 64 << 10]);
    while (all.len() as u64) < MOST {
        // Asked first: what a program wrote that is over by now lies there already.
        let last = over.load(SeqCst);
        let wait = if last { 0 } else { LOOKS.as_nanos() as _ };
        match poll(&mut [PollFd::new(&pipe, PollFlags::IN)], Some(&Timespec { tv_sec: 0, tv_nsec: wait })) {
            Ok(0) if last => break,
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            _ => {}
        }
        match pipe.read(&mut some) {
            Ok(0) => break,
            Ok(many) => {
                hears(&some[..many]);
                all.extend_from_slice(&some[..many]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    all
}

/// There one program gets only what it is given.
#[cfg(windows)]
fn all_of(mut pipe: impl Read, _: &AtomicBool, hears: impl Fn(&[u8])) -> Vec<u8> {
    let (mut all, mut some) = (vec![], vec![0; 64 << 10]);
    while (all.len() as u64) < MOST {
        match pipe.read(&mut some) {
            Ok(0) => break,
            Ok(many) => {
                hears(&some[..many]);
                all.extend_from_slice(&some[..many]);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    all
}

/// The lines of a complaint that say something.
pub fn complaint(err: &str) -> String {
    if err.contains("promisor remote") || err.contains("' not allowed") && err.contains("unable to read ") {
        return "A piece of this project is not on this computer, and Nova fetches nothing by itself. Run `git diff HEAD` here in a terminal, then look again.".into();
    }
    let useful = |line: &&str| !line.trim().is_empty() && !line.starts_with("hint:") && !line.starts_with("warning:");
    let words = err.lines().filter(useful).take(8).collect::<Vec<_>>().join("\n");
    let words = words.trim_start_matches("fatal: ").trim_start_matches("error: ");
    if words.is_empty() { "Git did not say why it failed.".into() } else { words.chars().take(1000).collect() }
}

fn end(child: &mut Child) {
    let id = child.id();
    #[cfg(unix)]
    let _ = nova_first::status(Command::new("/bin/kill").args(["-9", "--", &format!("-{id}")]));
    #[cfg(windows)]
    let _ = {
        use std::os::windows::process::CommandExt;
        nova_first::output(
            Command::new("taskkill").args(["/T", "/F", "/PID", &id.to_string()]).creation_flags(0x0800_0000),
        )
    };
    let _ = child.kill();
    let _ = child.wait();
}

pub const NO_GH: &str = "The program gh is not on this computer.";

/// GitHub's program, which knows who the person is, or what stands for it in a test.
pub trait Gh: Send + Sync {
    /// Runs in this folder, for as long as somebody would wait for an answer from far away.
    fn say(&self, folder: &Path, args: &[&str], input: &str) -> Result<Heard>;
}

pub struct Heard {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Heard {
    pub fn well(&self) -> bool {
        self.code == 0
    }

    pub fn signed_out(&self) -> bool {
        self.code == 4 || self.err.contains("HTTP 401") || self.err.contains("gh auth login")
    }
}

/// The person's own, at this place, or looked for each time when empty so an install while Nova runs is noticed.
pub struct Own(pub PathBuf);

impl Gh for Own {
    fn say(&self, folder: &Path, args: &[&str], input: &str) -> Result<Heard> {
        let path = (!self.0.as_os_str().is_empty()).then(|| self.0.clone()).or_else(|| find("gh"));
        let Some(program) = path else { return no(NoCode::Missing, NO_GH) };
        let gh = Program::new(program, folder).with("GH_NO_UPDATE_NOTIFIER", "1").with("NO_COLOR", "1");
        let limit = Duration::from_secs(if self.0.as_os_str().is_empty() { 60 } else { 180 });
        let said = gh.say(args, input.as_bytes(), limit)?;
        Ok(Heard {
            code: said.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&said.out).into_owned(),
            err: said.err,
        })
    }
}

/// `PATH` and the places installers use, which a window started from the desktop often does not have.
fn folders() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = env::var_os("PATH").map(|path| env::split_paths(&path).collect()).unwrap_or_default();
    if let Some(home) = env::home_dir() {
        all.push(home.join(".local/bin"));
    }
    if cfg!(unix) {
        all.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    if let Some(programs) = env::var_os("ProgramFiles") {
        all.extend(["Git/cmd", "GitHub CLI"].map(|below| Path::new(&programs).join(below)));
    }
    all
}

pub fn find(name: &str) -> Option<PathBuf> {
    let name = if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() };
    folders().iter().map(|folder| folder.join(&name)).find(|path| path.is_file() && is_one(path, None))
}

/// A Mac without tools for developers has a `git` of the system that is none: each call opens a window that wants to install
/// them. `tools`: where they are, else the system says it.
fn is_one(path: &Path, tools: Option<&OsStr>) -> bool {
    if cfg!(not(target_os = "macos")) || path != Path::new("/usr/bin/git") {
        return true;
    }
    let says =
        || nova_first::output(Command::new("/usr/bin/xcode-select").arg("-p")).ok().filter(|it| it.status.success());
    let tools = tools.map(OsStr::to_owned).or_else(|| Some(String::from_utf8(says()?.stdout).ok()?.trim().into()));
    tools.is_some_and(|it| Path::new(&it).join("usr/bin/git").is_file())
}

/// Its answer came only when the last one that held its pipe had ended, and a turn waited for that.
#[cfg(unix)]
#[test]
fn an_answer_is_whole_when_git_is_over_though_another_program_holds_its_pipe() {
    let folder = tempfile::tempdir().unwrap();
    let line = "sleep 60 & echo $! >&2; head -c 3000000 /dev/zero";
    let said = Program::shell(line, folder.path()).say(&[] as &[&str], b"", Duration::from_secs(20)).unwrap();
    let holds = said.err.trim().to_owned();
    let there = Command::new("/bin/kill").args(["-9", &holds]).status().unwrap();
    assert!(there.success(), "it still ran when the answer was there");
    assert_eq!((said.status.success(), said.out.len()), (true, 3_000_000));
}

/// One that is left alone, one that is dropped, and one that cannot open what it is asked for.
#[test]
fn a_git_that_stays_is_over_when_nobody_needs_it() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("a.txt"), "a\n").unwrap();
    let git = Program::new(find("git").unwrap(), folder.path());
    let begins = |stays| Talk::begins(&git, &["hash-object", "--stdin-paths"], Duration::from_millis(stays)).unwrap();
    let runs = |it: &Talk| matches!(it.child.lock().unwrap().try_wait(), Ok(None));
    let name = Some("78981922613b2afb6025042ff6bd878ac1994e85".to_owned());

    let it = begins(60_000);
    assert_eq!((it.ask("a.txt"), it.ask("a.txt"), it.over()), (name.clone(), name.clone(), false));
    let child = it.child.clone();
    drop(it);
    assert!(child.lock().unwrap().try_wait().unwrap().is_some(), "it is over when it is dropped");

    let it = begins(100);
    assert_eq!(it.ask("a.txt"), name);
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while !it.over() {
        assert!(std::time::Instant::now() < until, "it stays though nobody asks");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!runs(&it));
    assert_eq!(it.ask("a.txt"), None);

    let it = begins(60_000);
    assert_eq!((it.ask("a.txt"), it.ask("not there"), it.ask("a.txt")), (name, None, None));
}

/// A Mac that has no tools for developers has a `git` all the same, and each call of that one only opens a window of the system.
#[cfg(target_os = "macos")]
#[test]
fn the_git_that_only_asks_to_install_it_is_none() {
    let tools = tempfile::tempdir().unwrap();
    let git = Path::new("/usr/bin/git");
    assert!(!is_one(git, Some(tools.path().as_os_str())));
    std::fs::create_dir_all(tools.path().join("usr/bin")).unwrap();
    std::fs::write(tools.path().join("usr/bin/git"), "").unwrap();
    assert!(is_one(git, Some(tools.path().as_os_str())));
    assert!(is_one(Path::new("/opt/homebrew/bin/git"), Some(OsStr::new("/nowhere"))), "one that somebody brought");
}

#[cfg(all(test, unix))]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// It takes long to get a large repository, and nobody has to wait for that.
    #[test]
    fn what_is_stopped_ends_at_once_with_all_that_it_started() {
        let room = tempfile::tempdir().unwrap();
        let stops = Arc::new(AtomicBool::new(false));
        let mut it = Program::shell("sleep 30 & echo $! > pid; wait", room.path());
        it.stops = Some(stops.clone());
        let pid = room.path().join("pid");
        let (began, at) = (std::time::Instant::now(), pid.clone());
        thread::spawn(move || {
            while std::fs::read_to_string(&at).unwrap_or_default().is_empty() {
                thread::sleep(Duration::from_millis(5));
            }
            stops.store(true, SeqCst);
        });
        let no = it.say(&[] as &[&str], b"", Duration::from_secs(60)).err().unwrap();
        assert_eq!((no.code, &*no.words), (NoCode::Late, "It was stopped."));
        assert!(began.elapsed() < Duration::from_secs(15), "{:?}", began.elapsed());
        let pid = std::fs::read_to_string(pid).unwrap();
        let runs = || Command::new("kill").args(["-0", pid.trim()]).status().unwrap().success();
        while runs() {
            assert!(began.elapsed() < Duration::from_secs(20), "the one it started runs on");
            thread::sleep(Duration::from_millis(5));
        }
    }
}
