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
    runs: Runs,
    /// Git itself, see [`own`].
    #[cfg(windows)]
    own: Option<PathBuf>,
    /// It reads no file of the folder, so git starts no filter for it.
    #[cfg(windows)]
    reads_none: bool,
    /// Whose settings name the filters, where `runs` does not say it.
    #[cfg(windows)]
    set: Option<Arc<Folder>>,
    /// A line for `cmd`, which reads it as it stands: the usual quotes around an argument are none for it.
    #[cfg(windows)]
    line: Option<String>,
}

pub struct Said {
    pub status: ExitStatus,
    pub out: Vec<u8>,
    pub err: String,
}

/// A console that nobody sees, which is one more program. Whoever starts others needs it: without one Windows opens a window for
/// each of those.
#[cfg(windows)]
const HIDDEN_CONSOLE: u32 = 0x0800_0000;
/// None at all. Git then gives none to what it starts, and the shell that it starts makes one for itself when it has to. So this
/// is for a git that starts nothing without the shell.
#[cfg(windows)]
const NO_CONSOLE: u32 = 0x0000_0008;

/// Where Git for Windows has git itself: in the first of these since it is built another way, in the second on a computer with an
/// ARM processor, and for years in the third.
#[cfg(windows)]
const ITSELF: [&str; 3] = ["ucrt64", "clangarm64", "mingw64"];

/// What one finds of Git for Windows, in `cmd` or `bin`, is a small program that only starts git itself. Nothing: it is another
/// program, or a git that somebody else put together, and nobody knows what that one starts.
#[cfg(windows)]
fn own(path: &Path) -> Option<PathBuf> {
    let is = |folder: &Path, name: &str| folder.file_name().is_some_and(|it| it.eq_ignore_ascii_case(name));
    let path = &behind(path).unwrap_or_else(|| path.to_owned());
    let (folder, name) = (path.parent()?, path.file_name()?);
    let top = folder.parent().filter(|_| name == "git.exe" && (is(folder, "cmd") || is(folder, "bin")))?;
    if is(folder, "bin") && ITSELF.iter().any(|it| is(top, it)) {
        return Some(path.to_owned());
    }
    ITSELF.iter().map(|it| top.join(it).join("bin").join(name)).find(|it| it.is_file())
}

/// Scoop puts one more small program before all that it brings. A file beside it says where the one lies that it starts, and sometimes
/// with what words: then it is not the same without it.
#[cfg(windows)]
fn behind(path: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(path.with_extension("shim")).ok()?;
    let mut lines = text.lines().filter_map(|it| it.split_once('=')).map(|(name, it)| (name.trim(), it.trim()));
    let to = PathBuf::from(lines.next().filter(|it| it.0 == "path")?.1.trim_matches('"'));
    (to.is_absolute() && lines.all(|it| it.1.is_empty())).then_some(to)
}

/// What that small program says to git, for all that git starts: in which folders it finds its programs before all others, `git-lfs`
/// and the shell among them, and for which kind of system those are. Git itself says it only since some years.
#[cfg(windows)]
fn says(own: &Path) -> Option<(Vec<PathBuf>, OsString)> {
    let (bin, kind) = (own.parent()?, own.parent()?.parent()?);
    let all = vec![bin.into(), kind.parent()?.join("usr").join("bin"), settings::home().join("bin")];
    Some((all, kind.file_name()?.to_ascii_uppercase()))
}

impl Program {
    pub fn new(path: PathBuf, folder: &Path) -> Self {
        Self {
            #[cfg(windows)]
            own: own(&path),
            path,
            folder: folder.into(),
            env: vec![],
            first: vec![],
            runs: Runs::Theirs(None),
            #[cfg(windows)]
            reads_none: false,
            #[cfg(windows)]
            set: None,
            #[cfg(windows)]
            line: None,
        }
    }

    /// It asks git only for what reads no file of the folder.
    pub fn reads_none(self) -> Self {
        #[cfg(windows)]
        return Self { reads_none: true, ..self };
        #[cfg(not(windows))]
        self
    }

    /// The same filters may run as for `of`, which knows them.
    #[cfg(windows)]
    pub fn filters_as(self, of: &Self) -> Self {
        let Runs::Theirs(set) = &of.runs else { return self };
        Self { set: set.clone(), ..self }
    }

    pub fn with(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
        self.env.push((name, value.into()));
        self
    }

    /// Nothing that the settings of this folder name runs from now on.
    pub fn closes(self, dir: &Path, common: PathBuf) -> Self {
        let bare = Self { runs: Runs::All, env: vec![], ..self.clone() }.reads_none();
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
        let known = match &self.runs {
            Runs::Theirs(it) | Runs::Pressed(it) => it.as_ref().map(|it| it.now()).transpose()?,
            Runs::All => None,
        };
        #[cfg(unix)]
        let (mut command, path) = (Command::new(&self.path), folders());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        let (mut command, path) = self.starts(known.as_deref());
        command.args(&self.first).args(args).current_dir(&self.folder);
        #[cfg(windows)]
        self.line.iter().for_each(|line| _ = std::os::windows::process::CommandExt::raw_arg(&mut command, line));
        NOT_OURS.iter().for_each(|name| _ = command.env_remove(name));
        if let Ok(path) = env::join_paths(path) {
            command.env("PATH", path);
        }
        // Nobody sits in front of it.
        command.env("GIT_TERMINAL_PROMPT", "0").env("GH_PROMPT_DISABLED", "1").env("GIT_OPTIONAL_LOCKS", "0");
        match &self.runs {
            // A piece that is missing stays so: git would fetch it by itself, with a program that the folder names.
            Runs::Theirs(_) => {
                command.env("GIT_ALLOW_PROTOCOL", "none").env(SETTINGS, settings::given(known.as_deref(), false));
            }
            Runs::Pressed(_) => _ = command.env(SETTINGS, settings::given(known.as_deref(), true)),
            Runs::All => {}
        }
        command.envs(self.env.iter().map(|(name, value)| (name, value)));
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        Ok(command)
    }

    /// The program, and the folders in which what it starts is found.
    #[cfg(windows)]
    fn starts(&self, known: Option<&settings::Known>) -> (Command, Vec<PathBuf>) {
        use std::os::windows::process::CommandExt;
        let mut path = folders();
        // What the person pressed for goes the way that a terminal goes, for its hooks and its questions.
        let Some(own) = self.own.as_ref().filter(|_| !matches!(self.runs, Runs::Pressed(_))) else {
            let mut it = Command::new(&self.path);
            it.creation_flags(HIDDEN_CONSOLE);
            return (it, path);
        };
        let by_shell = known.map(|it| it.by_shell).or_else(|| Some(self.set.as_ref()?.known()?.by_shell));
        let mut it = Command::new(own);
        it.creation_flags(if self.reads_none || by_shell == Some(true) { NO_CONSOLE } else { HIDDEN_CONSOLE });
        if let Some((first, kind)) = says(own).filter(|_| *own != self.path) {
            path.splice(..0, first);
            it.env("MSYSTEM", kind);
            if env::var_os("PLINK_PROTOCOL").is_none() {
                it.env("PLINK_PROTOCOL", "ssh");
            }
        }
        (it, path)
    }

    /// Runs to the end, or is ended with all it started when it takes longer than `limit`.
    pub fn say(&self, args: &[impl AsRef<OsStr>], input: &[u8], limit: Duration) -> Result<Said> {
        let began = std::time::Instant::now();
        let left = || limit.saturating_sub(began.elapsed());
        let args: Vec<&OsStr> = args.iter().map(AsRef::as_ref).collect();
        let name = self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let failed = |e: std::io::Error| No { code: NoCode::Failed, words: format!("{name} could not run: {e}") };
        let mut command = self.command(&args)?;
        let mut child = nova_first::alone(|| command.spawn()).map_err(failed)?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let over = Arc::new(AtomicBool::new(false));
        let (out, err) = (told(stdout, &over), told(stderr, &over));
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
fn told(pipe: Option<impl Read + Pipe + Send + 'static>, over: &Arc<AtomicBool>) -> mpsc::Receiver<Vec<u8>> {
    let (tell, told) = mpsc::channel();
    let over = over.clone();
    thread::spawn(move || tell.send(pipe.map_or_else(Vec::new, |pipe| all_of(pipe, &over))));
    told
}

/// To the end of the pipe. Another program can hold that open for as long as it runs: one that git leaves behind, or any that got
/// it by chance (`nova_first::alone`). So it is also the end when git is over and nothing more lies in there.
#[cfg(unix)]
fn all_of(mut pipe: impl Read + Pipe, over: &AtomicBool) -> Vec<u8> {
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
            Ok(many) => all.extend_from_slice(&some[..many]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    all
}

/// There one program gets only what it is given.
#[cfg(windows)]
fn all_of(pipe: impl Read, _: &AtomicBool) -> Vec<u8> {
    let mut all = vec![];
    let _ = pipe.take(MOST).read_to_end(&mut all);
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

/// Scoop puts one more small program before it. The one here is none at all, so nothing but git itself can answer.
#[cfg(windows)]
#[test]
fn a_git_that_scoop_brought_is_started_without_its_small_programs() {
    let folder = tempfile::tempdir().unwrap();
    let (real, small) = (find("git").unwrap(), folder.path().join("git.exe"));
    std::fs::write(&small, "").unwrap();
    let answers = |words: String| {
        std::fs::write(small.with_extension("shim"), words).unwrap();
        let said = Program::new(small.clone(), folder.path()).say(&["--version"], b"", Duration::from_secs(20));
        said.is_ok_and(|it| it.out.starts_with(b"git version"))
    };
    assert!(answers(format!("path = \"{}\"\r\n", real.display())));
    assert!(answers(format!("path = {}", real.display())), "the first ones wrote no quotes");
    // Who has more to say to git there wants it said each time.
    assert!(!answers(format!("path = \"{}\"\r\nargs = -c core.pager=cat\r\n", real.display())));
    assert!(!answers("path = \"C:\\not there\\cmd\\git.exe\"".into()));
    // It would be looked for where this program happens to stand.
    std::fs::write(small.with_extension("shim"), "path = cmd\\git.exe").unwrap();
    assert_eq!(behind(&small), None);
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
