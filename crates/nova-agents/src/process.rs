//! A vendor's program as a child: lines of JSON in and out, and nothing left behind when it ends.

use crate::{
    runs::{self, Ran},
    straight::Source,
    words,
};
use nova_model::files;
use serde_json::Value;
use std::{
    collections::HashMap,
    env, fs, io,
    path::{Path, PathBuf},
    pin::pin,
    process::{Output, Stdio},
    sync::{Arc, LazyLock, Mutex, PoisonError, RwLock},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    sync::{mpsc, watch},
    time::timeout,
};

#[cfg(unix)]
use std::os::fd::OwnedFd as Pipe;
#[cfg(windows)]
use std::os::windows::io::OwnedHandle as Pipe;

/// A longer line is left out. Real ones reach some megabytes, when a tool gives back a picture.
const LINE: usize = 32 << 20;
/// So much room it keeps for the next one, twice, as long as its agent is there. Thirty of them wait for a message all day.
const ROOM: usize = 8 << 10;
/// That is so much for each.
pub(crate) const HOLDS: usize = 2 * ROOM;
const ERRORS: usize = 4 << 10;
/// For a program to say what it is and what it can do.
pub const LOOK: Duration = Duration::from_secs(15);

/// For one answer without a talk.
const THINK: Duration = Duration::from_secs(90);

/// So long the system has to take away what was ended. What it cannot end in that time belongs to nobody in Nova any more.
const GOES: Duration = Duration::from_secs(60);

/// What tells a Claude Code that it runs inside another one. Nova may itself have been started by an agent.
const NOT_OURS: [&str; 13] = [
    "CLAUDECODE",
    "CLAUDE_AGENT_SDK_VERSION",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_TASK_LIST_ID",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
    // Of the thread that Nova may have been started in. Each run gets its own.
    nova_model::tools::PROOF,
];

/// Where a program is, and what has to come before its own arguments.
#[derive(Debug, Default, PartialEq)]
pub struct Program {
    path: PathBuf,
    first: Vec<PathBuf>,
    home: Option<Home>,
    /// Nova only asks it something, and nobody pressed for more: it opens nothing on the screen.
    quiet: bool,
    /// Words of the environment that say nothing to it.
    blank: Vec<&'static str>,
    /// What it gets to know beside the environment of Nova.
    knows: Vec<(&'static str, String)>,
}

/// What a program may not do while Nova only asks it something: open a page, an app or a dialog, or show a notice. Some
/// heed no word about that and call the system themselves, so the system says no. All else stays as it is; `ps` belongs to
/// the system's own user and would not start.
const OPENS_NOTHING: &str = r#"(version 1)
(allow default)
(deny lsopen)
(deny appleevent-send)
(deny process-exec (literal "/usr/bin/osascript"))
(deny mach-lookup (global-name "com.apple.usernoted.client") (global-name "com.apple.usernotifications.usernotificationservice"))
(allow process-exec* (with no-sandbox) (literal "/bin/ps"))"#;

/// Where a program keeps one of several sign-ins, and the word of its maker that says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Home {
    pub word: &'static str,
    pub folder: PathBuf,
    /// Words that would sign it in as somebody else. They belong to the first one.
    pub not: &'static [&'static str],
}

/// The folder of this sign-in, or of the first one: where the word of its maker says, else below the person's own.
pub fn home_of(home: Option<&Home>, word: &str, usual: &str) -> Option<PathBuf> {
    if let Some(home) = home {
        return Some(home.folder.clone());
    }
    if let Some(folder) = &*LIVES.read().unwrap_or_else(PoisonError::into_inner) {
        return Some(folder.join(usual));
    }
    let test = cfg!(test) || cfg!(debug_assertions) && env::var_os("NEXTEST").is_some();
    assert!(!test, "a test looks into the person's own {usual}: say `lives_in` first");
    env::var_os(word).map(PathBuf::from).or_else(|| Some(env::home_dir()?.join(usual)))
}

/// The same by its name alone: nobody looks into it. `word`: the one that moves it, for a program that has such a word.
pub fn place_of(word: Option<&str>, usual: &str) -> Option<PathBuf> {
    word.and_then(env::var_os).map(PathBuf::from).or_else(|| Some(env::home_dir()?.join(usual)))
}

/// Where whoever manages this computer sets a program for everybody there. A test has a folder of its own for it.
pub fn managed_in(usual: &str) -> PathBuf {
    let lives = LIVES.read().unwrap_or_else(PoisonError::into_inner);
    lives.as_ref().map_or_else(|| usual.into(), |it| it.join("managed"))
}

/// Where a test has the first sign-in of each agent, in place of the person's own folder.
static LIVES: RwLock<Option<PathBuf>> = RwLock::new(None);

pub fn lives_in(folder: PathBuf) {
    *LIVES.write().unwrap_or_else(PoisonError::into_inner) = Some(folder);
}

impl Home {
    /// What one types so that this command is about this sign-in, and no other after it in the same shell.
    pub fn typed(&self, command: &str) -> String {
        let (word, folder) = (self.word, self.folder.display().to_string());
        if cfg!(windows) {
            format!("$env:{word}='{}'; {command}", folder.replace('\'', "''"))
        } else {
            format!("{word}='{}' {command}", folder.replace('\'', r"'\''"))
        }
    }
}

impl Program {
    /// For a question that nobody pressed for.
    pub fn quietly(self) -> Self {
        Self { quiet: true, ..self }
    }

    pub fn with(self, home: Option<&Home>) -> Self {
        Self { home: home.cloned(), ..self }
    }

    /// These say nothing to it. They are there with a space in them: what is not there, some take from a file `.env`.
    pub fn blank(mut self, names: &[&'static str]) -> Self {
        self.blank.extend(names);
        self
    }

    pub fn knowing(self, knows: Vec<(&'static str, String)>) -> Self {
        Self { knows, ..self }
    }

    /// What is started by this file: itself, or Node with it.
    pub fn of(file: PathBuf) -> Option<Self> {
        let mut head = [0; 64];
        let many = io::Read::read(&mut fs::File::open(&file).ok()?, &mut head).ok()?;
        let head = String::from_utf8_lossy(&head[..many]);
        let node = head.lines().next().is_some_and(|it| it.starts_with("#!") && it.contains("node"));
        if !node {
            return Some(Self { path: file, ..Program::default() });
        }
        Some(Self { path: find(Path::new("node"))?.path, first: vec![file], ..Program::default() })
    }

    /// The file that is this program and nobody else's: not the Node that runs it, and no name that leads to it.
    pub fn file(&self) -> Option<PathBuf> {
        files::real(self.first.last().unwrap_or(&self.path)).ok()
    }

    /// The same, started by its file and by no name that leads to it.
    pub fn straight(self) -> Self {
        let real = |it: PathBuf| files::real(&it).unwrap_or(it);
        Self { path: real(self.path), first: self.first.into_iter().map(real).collect(), ..self }
    }

    /// Runs it to its end, as `by_shell` does. `env`: what it gets to know beside the rest.
    pub async fn does(&self, args: &[&str], folder: &Path, env: &[(&str, &str)]) -> io::Result<(String, Option<i32>)> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).into()).collect();
        let mut command = self.command(&args, folder);
        command.envs(env.iter().copied());
        let it = Process::run(command, None, None)?;
        _ = runs::begins(None, &it.tree);
        Ok(to_its_end(it).await)
    }

    fn command(&self, args: &[String], folder: &Path) -> Command {
        let shut = cfg!(target_os = "macos") && self.quiet;
        let mut command = Command::new(if shut { Path::new("/usr/bin/sandbox-exec") } else { &self.path });
        #[cfg(windows)]
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        if shut {
            command.args(["-p", OPENS_NOTHING]).arg(&self.path);
        }
        if self.quiet {
            command.env("NO_BROWSER", "1").env("BROWSER", "true");
            // Without a screen nothing there opens a window.
            if cfg!(all(unix, not(target_os = "macos"))) {
                command.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
            }
        }
        command.args(&self.first).args(args).current_dir(folder).kill_on_drop(true);
        NOT_OURS.iter().for_each(|name| _ = command.env_remove(name));
        self.blank.iter().for_each(|name| _ = command.env(name, " "));
        command.envs(self.knows.iter().map(|(name, value)| (name, value)));
        if let Ok(path) = env::join_paths(folders()) {
            command.env("PATH", path);
        }
        if let Some(home) = &self.home {
            home.not.iter().for_each(|name| _ = command.env_remove(name));
            command.env(home.word, &home.folder);
        }
        #[cfg(unix)]
        command.process_group(0);
        command
    }

    /// What it prints for a short question, whatever its exit code.
    pub async fn print(&self, args: &[&str], folder: &Path) -> Option<String> {
        self.prints(args, folder, &[], LOOK).await
    }

    pub async fn prints(&self, args: &[&str], folder: &Path, env: &[(&str, &str)], within: Duration) -> Option<String> {
        let out = self.asks(args, folder, env, None, within).await?;
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Starts it, gives it the question, and waits for all that it says. When it takes longer, or whoever wants to know goes
    /// away, it is ended with all that it started: behind a program of npm is another one, and that one went on alone.
    pub(crate) async fn asks(
        &self,
        args: &[&str],
        folder: &Path,
        env: &[(&str, &str)],
        question: Option<String>,
        within: Duration,
    ) -> Option<Output> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).into()).collect();
        let mut command = self.command(&args, folder);
        command.envs(env.iter().copied()).stdout(Stdio::piped()).stderr(Stdio::piped());
        command.stdin(if question.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut child = nova_first::alone(|| command.spawn()).ok()?;
        // Nothing when it has ended already. What it said is still there to be read.
        let tree = Tree::asked(&child).ok();
        let to = child.stdin.take();
        let say = async move {
            if let (Some(mut to), Some(question)) = (to, question) {
                _ = to.write_all(question.as_bytes()).await;
            }
        };
        let mut all = pin!(async { tokio::join!(child.wait_with_output(), say).0 });
        // It goes before `all` does: once the program itself is gone, nobody finds what that had started.
        let mut asked = Asked::new(tree);
        let out = timeout(within, &mut all).await.ok()?.ok()?;
        asked.over();
        Some(out)
    }

    /// What it prints, or why it does not: what it complained of, and nothing when it never came to an end.
    pub async fn says(&self, args: &[&str], folder: &Path) -> Result<String, String> {
        self.tells(args, folder, &[], LOOK).await
    }

    /// The same for what takes longer. Whatever it asks gets no answer.
    pub async fn tells(
        &self,
        args: &[&str],
        folder: &Path,
        env: &[(&str, &str)],
        within: Duration,
    ) -> Result<String, String> {
        let Some(out) = self.asks(args, folder, env, None, within).await else { return Err(String::new()) };
        let [said, complained] = [out.stdout, out.stderr].map(|it| String::from_utf8_lossy(&it).into_owned());
        if out.status.success() { Ok(said) } else { Err(if complained.trim().is_empty() { said } else { complained }) }
    }

    /// What it prints for a question that it reads from its input, when it ends well. A question holds what others wrote,
    /// always as JSON. There each letter can be written as its number, so no program finds the name of a file or a skill
    /// in it to put along, and its model reads the same words.
    pub async fn think(&self, args: &[&str], question: String) -> Option<String> {
        let question = question.replace('@', "\\u0040").replace('$', "\\u0024").replace("/skill:", "\\u002fskill:");
        let out = self.asks(args, &env::temp_dir(), &[], Some(question), THINK).await?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// A program that was asked something. Whoever drops this before the answer ends it.
struct Asked(Option<Arc<Tree>>);

impl Asked {
    fn new(tree: Option<Tree>) -> Self {
        let tree = tree.map(Arc::new);
        tree.iter().for_each(|it| _ = runs::begins(None, it));
        Self(tree)
    }

    /// It ended by itself. What it left behind is no question any more, and goes on as its maker wants it.
    fn over(&mut self) {
        self.0 = None;
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let Some(tree) = self.0.take() else { return };
        tree.end();
        if let Ok(on) = tokio::runtime::Handle::try_current() {
            on.spawn(async move { tree.gone().await });
        }
    }
}

/// The programs that a person had to show us, by the name they are looked for with.
static CHOSEN: LazyLock<RwLock<HashMap<PathBuf, PathBuf>>> = LazyLock::new(RwLock::default);

/// From now on this file is the program of that name. Nothing: it is looked for again. An empty path: Nova does not use it.
pub fn choose(name: &Path, file: Option<PathBuf>) {
    let mut chosen = CHOSEN.write().unwrap_or_else(PoisonError::into_inner);
    match file {
        Some(file) => _ = chosen.insert(name.into(), file),
        None => _ = chosen.remove(name),
    }
}

/// The person took it out of Nova. Its program stays where it is.
pub fn is_out(name: &Path) -> bool {
    CHOSEN.read().unwrap_or_else(PoisonError::into_inner).get(name).is_some_and(|file| file.as_os_str().is_empty())
}

/// Its file is on this computer, also when Nova does not use it. Nothing is started for that.
pub fn lies_here(name: &Path) -> bool {
    folders().iter().any(|folder| file(folder, name).is_some())
}

/// Every program of that name on this computer, each by the way that `find` would take to it, and each file once.
pub fn all(name: &Path) -> Vec<PathBuf> {
    let mut seen = vec![];
    let all = folders().into_iter().filter_map(|folder| file(&folder, name));
    all.filter(|it| {
        let own = real(it.clone()).file().unwrap_or_else(|| it.clone());
        let new = !seen.contains(&own);
        seen.push(own);
        new
    })
    .collect()
}

/// The file that Nova starts, and the others of that name. Nothing where there is only one.
pub fn several(name: &Path) -> (String, Vec<String>) {
    let Some(own) = find(name).and_then(|it| it.file()) else { return Default::default() };
    let mut others = all(name);
    others.retain(|it| real(it.clone()).file().as_ref() != Some(&own));
    let said = |it: PathBuf| it.display().to_string();
    if others.is_empty() {
        return Default::default();
    }
    (way(name).map(said).unwrap_or_default(), others.into_iter().map(said).collect())
}

/// The way to the one that `find` gives, before the links on it are followed.
pub fn way(name: &Path) -> Option<PathBuf> {
    locate(name, || folders().iter().find_map(|folder| file(folder, name)))
}

/// The one the person chose while it is there. Else it looks along `PATH` and the places installers use, which a window
/// started from the desktop often does not have.
pub fn find(name: &Path) -> Option<Program> {
    way(name).map(real)
}

fn locate(name: &Path, search: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    let chosen = CHOSEN.read().unwrap_or_else(PoisonError::into_inner).get(name).cloned();
    match chosen {
        Some(file) if file.as_os_str().is_empty() => None,
        Some(file) if file.is_file() => Some(file),
        _ if name.components().count() > 1 => name.is_file().then(|| name.into()),
        _ => search(),
    }
}

fn file(folder: &Path, name: &Path) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &["exe", "cmd"] } else { &[""] };
    endings.iter().map(|end| folder.join(name).with_extension(end)).find(|path| path.is_file())
}

fn on_path() -> Vec<PathBuf> {
    env::var_os("PATH").map(|path| env::split_paths(&path).collect()).unwrap_or_default()
}

/// What one types to run it with `rest` where its name alone would not do: a terminal does not know yet where an installer
/// has just put it. Empty: the name does.
pub fn typed(name: &Path, rest: &str) -> String {
    typed_in(&on_path(), &folders(), name, rest)
}

fn typed_in(known: &[PathBuf], all: &[PathBuf], name: &Path, rest: &str) -> String {
    let path = locate(name, || {
        let (folder, path) = all.iter().find_map(|folder| Some((folder, file(folder, name)?)))?;
        (!known.contains(folder)).then_some(path)
    });
    let Some(path) = path else { return String::new() };
    let path = path.display().to_string();
    let plain = |c: char| c.is_alphanumeric() || " ._/-:".contains(c) || cfg!(windows) && c == '\\';
    // PowerShell needs the call operator before a quoted program.
    let (call, quote) = if cfg!(windows) { ("& ", "''") } else { ("", r"'\''") };
    match (path.chars().all(plain), path.contains(' ')) {
        (false, _) => format!("{call}'{}' {rest}", path.replace('\'', quote)),
        (true, true) => format!("{call}\"{path}\" {rest}"),
        (true, false) => format!("{path} {rest}"),
    }
}

/// The same, by its name where that does.
pub(crate) fn types(name: &Path, rest: &str) -> String {
    Some(typed(name, rest)).filter(|it| !it.is_empty()).unwrap_or_else(|| format!("{} {rest}", name.display()))
}

/// A second account has no `look` of its own. Its two commands need the same program as the first one's.
pub(crate) fn signing(name: &Path, home: Option<&Home>, login: &str, get: &'static str) -> crate::Help {
    let command = types(name, login);
    let there = |line: &str| home.map_or_else(|| line.to_owned(), |it| it.typed(line));
    let sign_out = command.strip_suffix("login").map(|before| there(&format!("{before}logout")));
    crate::Help { sign_in: Some(there(&command)), sign_out, get: Some(get), no_model: false }
}

/// Where `find` looks, in this order.
pub fn folders() -> Vec<PathBuf> {
    let mut all = on_path();
    if let Some(home) = env::home_dir() {
        let own = [".local/bin", ".grok/bin", ".opencode/bin", ".npm-global/bin", ".bun/bin", ".volta/bin"];
        all.extend(own.map(|below| home.join(below)));
        all.extend(of_nvm(&home.join(".nvm/versions/node")));
    }
    // WinGet makes no link where it may not, and puts the folder of the program on the path instead.
    let own = [
        "Programs/OpenAI/Codex/bin",
        "agy/bin",
        "devin/cli/bin",
        "omp",
        "Tern/omp/bin",
        "Microsoft/WinGet/Links",
        "Microsoft/WinGet/Packages/Anomaly.OpenCode_Microsoft.Winget.Source_8wekyb3d8bbwe",
    ];
    for (place, below) in own.map(|it| ("LOCALAPPDATA", it)).into_iter().chain([("APPDATA", "npm")]) {
        all.extend(env::var_os(place).map(|place| PathBuf::from(place).join(below)));
    }
    if cfg!(unix) {
        all.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    all
}

/// nvm gives each version of Node programs of its own, and only a shell knows which one counts. The newest is first.
fn of_nvm(versions: &Path) -> Vec<PathBuf> {
    let number = |folder: &PathBuf| -> Vec<u64> {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        name.trim_start_matches('v').split('.').filter_map(|n| n.parse().ok()).collect()
    };
    let mut all: Vec<PathBuf> = fs::read_dir(versions).into_iter().flatten().flatten().map(|it| it.path()).collect();
    all.sort_by_key(|folder| std::cmp::Reverse(number(folder)));
    all.into_iter().map(|folder| folder.join("bin")).collect()
}

/// npm puts a `.cmd` file in front of a program, which only a shell can start. Finds what it starts.
fn real(path: PathBuf) -> Program {
    let behind = || {
        let text = path.extension().filter(|end| *end == "cmd").and_then(|_| fs::read_to_string(&path).ok())?;
        let folder = path.parent()?;
        let below = |part: &str| Some(folder.join(part.strip_prefix("%dp0%")?.trim_start_matches('\\')));
        let target = text.split('"').filter_map(below).rfind(|target| target.is_file())?;
        if target.extension()? == "exe" {
            return Some(Program { path: target, ..Program::default() });
        }
        let beside = folder.join("node.exe");
        let node = if beside.is_file() { beside } else { find(Path::new("node"))?.path };
        Some(Program { path: node, first: vec![target], ..Program::default() })
    };
    behind().unwrap_or(Program { path, ..Program::default() })
}

/// Runs a line for the person's own shell to its end: the end of what it said, and its code. Whoever drops this ends it, with
/// all that it started.
pub async fn by_shell(line: &str, folder: &Path) -> io::Result<(String, Option<i32>)> {
    #[cfg(windows)]
    let command = {
        let mut command = Program { path: "cmd".into(), ..Program::default() }.command(&[], folder);
        // Between the outer quotes `cmd` takes everything as it stands.
        command.raw_arg(format!("/d /s /c \"{line}\""));
        command
    };
    #[cfg(unix)]
    let command = {
        // Only the engine holds the writing end. On its death the reader ends this private process group.
        let guard = r#"exec 3<&0; (read -r _ <&3; kill -KILL 0) & exec "$@" </dev/null 3<&-"#;
        let shell = env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
        let mut cmd = Program { path: "/bin/sh".into(), ..Program::default() }.command(&[], folder);
        cmd.args(["-c", guard, "check"]).arg(shell).args(["-lc", line]);
        cmd
    };
    Ok(to_its_end(Process::run(command, None, None)?).await)
}

/// Which program has which one over it, two numbers a line. A small server has no `ps`.
#[cfg(target_os = "linux")]
macro_rules! over {
    () => {
        r#"cat /proc/[0-9]*/status | awk '$1 == "Pid:" { id = $2 } $1 == "PPid:" { print id, $2 }'"#
    };
}
#[cfg(all(unix, not(target_os = "linux")))]
macro_rules! over {
    () => {
        "ps -A -o pid= -o ppid="
    };
}

/// Waits until nobody holds the other end of its input any more. Then the program with the number `$1` ends with all below it,
/// and with all of its group, which this is in too. Each is held still first, and it looks again until nothing is new: else one
/// that begins meanwhile would live on. Not before Nova is gone altogether: whoever is held still in that moment is woken and
/// hung up by the system, and what stands below it is found by nobody.
#[cfg(unix)]
const WATCH: &str = concat!(
    r#"trap '' HUP INT TERM
read -r _
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    [ "$("#,
    over!(),
    r#" | awk -v me=$$ '$1 == me { print $2 }')" = "$PPID" ] || break
done
below() {
"#,
    over!(),
    r#" | awk -v tops="$*" 'BEGIN { split(tops, all, " "); for (n in all) top[all[n]] }
{ over[$1] = $2 }
END {
    for (id in over) {
        at = id
        for (n = 0; n < 64 && !(at in top) && (at in over); n++) at = over[at]
        if (at in top) print id
    }
}' | sort -n
}
all=$(below "$1")
for _ in 1 2 3 4 5 6 7 8 9; do
    kill -STOP $all
    more=$(below $all)
    [ "$more" = "$all" ] && break
    all=$more
done
kill -KILL $all
kill -KILL 0"#
);

/// What stands in the line of each watch, and behind it the program and the session.
#[cfg(unix)]
pub(crate) const WATCHES: &str = "nova-watch";

/// Ends this program with all that it started once the engine is gone, and gives what only the engine holds. On Windows its
/// job does that.
///
/// It is in the group of the program, so nobody else can get that number. And it holds the engine's ends of the pipes to it:
/// one that saw them close would end by itself, before anybody knows what stands below it.
#[cfg(unix)]
fn watched(program: &tokio::process::Child, session: Option<uuid::Uuid>) -> io::Result<io::PipeWriter> {
    use std::os::fd::AsFd;
    let gone = || io::Error::other("it ended at once");
    let id = program.id().ok_or_else(gone)?;
    let to = program.stdin.as_ref().ok_or_else(gone)?.as_fd().try_clone_to_owned()?;
    let from = program.stdout.as_ref().ok_or_else(gone)?.as_fd().try_clone_to_owned()?;
    // `sh` is `bash` on a Mac, and holds 1.5 MB.
    let mut it = if cfg!(target_os = "macos") { Command::new("/bin/dash") } else { Command::new("/bin/sh") };
    it.args(["-c", WATCH, WATCHES, &id.to_string(), &session.map_or_else(String::new, |it| it.to_string())]);
    it.env_clear().env("PATH", "/usr/bin:/bin").current_dir("/").process_group(id as i32).stdout(to).stderr(from);
    let (mut watch, here) = nova_first::alone(|| {
        let (waits, here) = io::pipe()?;
        Ok::<_, io::Error>((it.stdin(waits).spawn()?, here)) // in `alone(`
    })?;
    // It ends with the group.
    tokio::spawn(async move { watch.wait().await });
    Ok(here)
}

async fn to_its_end(mut it: Process) -> (String, Option<i32>) {
    let code = it.exit.wait_for(Option::is_some).await.ok().and_then(|code| code.flatten());
    let said = it.errors.lock().unwrap_or_else(PoisonError::into_inner);
    (String::from_utf8_lossy(&said.0).into_owned(), code)
}

/// The last complaints, and when they came.
type Errors = Arc<Mutex<(Vec<u8>, Option<Instant>)>>;

/// A complaint older than this has nothing to do with the end of the program.
const FRESH: Duration = Duration::from_secs(2);

pub struct Process {
    /// Ends when the program has ended.
    pub lines: mpsc::Receiver<Value>,
    /// Updated whenever the program prints something on stderr.
    pub said: watch::Receiver<Option<Instant>>,
    pen: mpsc::UnboundedSender<Vec<u8>>,
    errors: Errors,
    exit: watch::Receiver<Option<Option<i32>>>,
    pub tree: Arc<Tree>,
    pub(crate) own: runs::Own,
    /// See `watched`. It closes when the engine ends, however that is.
    #[cfg(unix)]
    _here: Option<io::PipeWriter>,
}

impl Process {
    /// `env`: what only this program and those it starts get to know.
    pub fn start(program: &Program, args: &[String], folder: &Path, env: &[(String, String)]) -> io::Result<Self> {
        Self::speaks(program, args, folder, env, None)
    }

    /// The same, and what it says goes the short way where it can.
    pub(crate) fn speaks(
        program: &Program,
        args: &[String],
        folder: &Path,
        env: &[(String, String)],
        short: Option<Source>,
    ) -> io::Result<Self> {
        let mut command = program.command(args, folder);
        command.envs(env.iter().cloned());
        let session = runs::session_in(env);
        let mut it = Self::run(command, Some(session), short)?;
        if let Some(session) = session {
            it.own = runs::begins(Some(session), &it.tree);
        }
        Ok(it)
    }

    /// For what Nova itself wants to know. That is no work of anybody, and `runs` knows it.
    pub fn asks(program: &Program, args: &[String], folder: &Path) -> io::Result<Self> {
        let it = Self::run(program.command(args, folder), Some(None), None)?;
        _ = runs::begins(None, &it.tree);
        Ok(it)
    }

    /// `talks`: it says lines of JSON, for this session or for Nova itself, and ends with the engine. Else all that it says goes
    /// with its complaints through one pipe, so it keeps its order.
    fn run(mut command: Command, talks: Option<Option<uuid::Uuid>>, short: Option<Source>) -> io::Result<Self> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let (mut child, one) = nova_first::alone(|| {
            let one = if talks.is_some() {
                None
            } else {
                let (out, into) = io::pipe()?;
                command.stdout(into.try_clone()?).stderr(into);
                Some(std::process::ChildStderr::from(Pipe::from(out)))
            };
            Ok::<_, io::Error>((command.spawn()?, one)) // in `alone(`
        })?;
        // It keeps the writing ends, and the pipe would never end.
        drop(command);
        let tree = Arc::new(Tree::of(&child)?);
        child.id().into_iter().for_each(nova_first::behind);

        // Without it the program runs all the same.
        #[cfg(unix)]
        let here = talks.and_then(|session| watched(&child, session).ok());
        let gone = || io::Error::other("a pipe is missing");
        let stderr = one.map(tokio::process::ChildStderr::from_std).transpose()?.or_else(|| child.stderr.take());
        let (mut stdin, stderr) = (child.stdin.take().ok_or_else(gone)?, stderr.ok_or_else(gone)?);
        let (into, lines) = mpsc::channel(256);
        let errors = Errors::default();
        let (said_tx, said) = watch::channel(None);
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(read(stdout, into, short));
        }
        let (pen, mut wanted) = mpsc::unbounded_channel::<Vec<u8>>();
        tokio::spawn(async move {
            while let Some(line) = wanted.recv().await {
                if stdin.write_all(&line).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        let mut complaints = tokio::spawn(keep_last(stderr, errors.clone(), said_tx));
        let (tell_exit, exit) = watch::channel(None);
        let whole = tree.clone();
        tokio::spawn(async move {
            let code = child.wait().await.ok().and_then(|status| status.code());
            // What it left running would keep the pipes open.
            whole.end();
            // Its last complaint may still be in the pipe.
            _ = timeout(Duration::from_millis(500), &mut complaints).await;
            _ = tell_exit.send(Some(code));
            // Until then it is known whose they were.
            whole.gone().await;
        });
        let own = Default::default();
        Ok(Self {
            lines,
            said,
            pen,
            errors,
            exit,
            tree,
            own,
            #[cfg(unix)]
            _here: here,
        })
    }

    /// All that is there now, also what nobody has seen yet.
    pub fn members(&self) -> Option<Vec<u32>> {
        #[cfg(windows)]
        let all = self.tree.sees(&runs::procs());
        #[cfg(unix)]
        let all = self.tree.members();
        all.ok().filter(|ids| !ids.is_empty())
    }

    /// The commands that the program runs: what was started by it, or by what it had `known` before.
    pub fn commands(&self, known: &[u32]) -> Option<Vec<Ran>> {
        runs::commands(&self.tree, known)
    }

    /// Ends all that runs but what is to stay, without waiting for it.
    pub fn stop_now(&self, keep: &[u32]) {
        self.commands(keep).iter().flatten().for_each(runs::cut);
    }

    /// Keep the agent and its existing helpers. Never use a process number supplied by a tool.
    pub async fn stop_commands(&self, keep: &[u32]) -> bool {
        if keep.is_empty() {
            return false;
        }
        let until = Instant::now() + Duration::from_millis(400);
        loop {
            let Some(all) = self.commands(keep) else { return false };
            if all.is_empty() {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            all.iter().for_each(runs::cut);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub fn write(&self, line: &Value) {
        _ = self.pen.send(format!("{line}\n").into_bytes());
    }

    /// All that it complained about just now.
    pub fn complaints(&self) -> String {
        let fresh = |(text, at): &(Vec<u8>, Option<Instant>)| {
            at.filter(|at| at.elapsed() < FRESH).map(|_| String::from_utf8_lossy(text).into_owned())
        };
        self.errors.lock().ok().and_then(|errors| fresh(&errors)).unwrap_or_default()
    }

    /// Why it ended, for the person: its exit code and the last thing it complained about.
    pub async fn last_words(&mut self) -> String {
        let code = timeout(Duration::from_secs(1), self.exit.wait_for(Option::is_some)).await;
        let code = code.ok().and_then(|code| code.ok().and_then(|code| code.flatten()));
        let errors = self.complaints();
        let blames = |line: &String| !line.is_empty() && !line.to_lowercase().starts_with("warning");
        let last = errors.lines().rev().map(words::plain).find(blames).unwrap_or_default();
        match (code, last.is_empty()) {
            (Some(code), true) => format!(" (exit {code})"),
            (Some(code), false) => format!(" (exit {code}): {}", words::one_line(&last, 200)),
            (None, true) => String::new(),
            (None, false) => format!(": {}", words::one_line(&last, 200)),
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.tree.end();
    }
}

async fn read(out: impl AsyncRead + Unpin, into: mpsc::Sender<Value>, short: Option<Source>) {
    let mut out = BufReader::with_capacity(ROOM, out);
    let (mut line, mut too_long) = (Vec::new(), false);
    loop {
        let (size, ends) = match out.fill_buf().await {
            Ok(more) if !more.is_empty() => {
                let end = more.iter().position(|byte| *byte == b'\n');
                let size = end.map_or(more.len(), |end| end + 1);
                too_long |= line.len() + size > LINE;
                if too_long {
                    line.clear();
                    line.shrink_to(ROOM);
                } else {
                    line.extend_from_slice(&more[..size]);
                }
                (size, end.is_some())
            }
            _ => (0, true),
        };
        out.consume(size);
        if ends {
            let gone = if short.as_ref().is_some_and(|short| short.goes(&line)) {
                false
            } else if let Some(value) = words::parse(&line) {
                into.send(value).await.is_err()
            } else {
                short.iter().for_each(Source::was_none);
                false
            };
            if gone || size == 0 {
                return;
            }
            line.clear();
            line.shrink_to(ROOM);
            too_long = false;
        }
    }
}

async fn keep_last(mut out: impl AsyncRead + Unpin, kept: Errors, said: watch::Sender<Option<Instant>>) {
    let mut more = [0; 1024];
    while let Ok(size @ 1..) = out.read(&mut more).await {
        let now = Instant::now();
        if let Ok(mut kept) = kept.lock() {
            let (kept, at) = &mut *kept;
            *at = Some(now);
            kept.extend_from_slice(&more[..size]);
            let extra = kept.len().saturating_sub(ERRORS);
            kept.drain(..extra);
        }
        _ = said.send(Some(now));
    }
}

/// Which of these runs `target`, when that is certain. `others`: the rest that is known to run, or nothing when more may.
pub fn which<'a>(all: &'a [Ran], target: &str, others: Option<&[&str]>) -> Option<&'a Ran> {
    let mine: Vec<_> = all.iter().filter(|it| it.says(target)).collect();
    let others = match (&mine[..], others) {
        // The same one twice: this can be the other one.
        ([one], others) => return others.is_none_or(|all| all.iter().all(|it| !one.says(it))).then_some(*one),
        ([], Some(others)) => others,
        _ => return None,
    };
    let (known, left): (Vec<_>, Vec<_>) = all.iter().partition(|it| others.iter().any(|other| it.says(other)));
    if let ([one], true) = (&left[..], known.len() == others.len()) { Some(*one) } else { None }
}

impl Tree {
    /// Until the system has taken away all that was ended. That takes a moment, and longer on a busy computer.
    pub(crate) async fn gone(&self) {
        let until = Instant::now() + GOES;
        while !self.is_over() && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// The program and everything it started, whether it was ended, and what it has outside of its job. A job ends with its last
/// handle, so also when Nova itself is killed.
#[cfg(windows)]
pub struct Tree(
    std::os::windows::io::OwnedHandle,
    Option<u32>,
    std::sync::atomic::AtomicBool,
    Option<Arc<nova_first::Joins>>,
    std::sync::OnceLock<Arc<runs::Beside>>,
);

#[cfg(windows)]
impl Tree {
    fn of(child: &tokio::process::Child) -> io::Result<Self> {
        Self::with(child, windows_sys::Win32::System::JobObjects::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
    }

    /// The same for a question. What it leaves behind when it has answered goes on, and may leave the job: the `update` of a
    /// program can end after the program.
    fn asked(child: &tokio::process::Child) -> io::Result<Self> {
        Self::with(child, windows_sys::Win32::System::JobObjects::JOB_OBJECT_LIMIT_BREAKAWAY_OK)
    }

    fn with(child: &tokio::process::Child, limit: u32) -> io::Result<Self> {
        use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::*;
        let program = child.raw_handle().ok_or_else(|| io::Error::other("it ended at once"))?;
        // SAFETY: the job is checked and then owned here, `limits` has the size and type the call asks for, and
        // `program` stays open as long as `child`.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = limit;
            let size = size_of_val(&limits) as u32;
            let what = JobObjectExtendedLimitInformation;
            // Before the program is in it, and only where somebody asks later who came.
            let joins = match limit {
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE => Some(Arc::new(nova_first::Joins::of(job.as_handle())?)),
                _ => None,
            };
            if SetInformationJobObject(job.as_raw_handle(), what, (&raw const limits).cast(), size) == 0
                || AssignProcessToJobObject(job.as_raw_handle(), program) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(job, child.id(), false.into(), joins, Default::default()))
        }
    }

    /// The same for a command without an agent's program over it.
    pub fn apart(child: &tokio::process::Child) -> io::Result<Self> {
        Self::of(child).map(|it| Self(it.0, None, it.2, it.3, it.4))
    }

    /// The program of an agent, and no question.
    pub(crate) fn looks_beside(&self, session: uuid::Uuid) {
        if let Some((id, joins)) = self.1.zip(self.3.clone()) {
            _ = self.4.set(runs::Beside::of(session, id, joins));
        }
    }

    pub(crate) fn beside(&self) -> Option<&runs::Beside> {
        self.4.get().map(|it| &**it)
    }

    /// As far as anybody has seen them: no list of all programs is made for it.
    pub fn members(&self) -> io::Result<Vec<u32>> {
        let mut all = self.in_job()?;
        let more = self.beside().map(runs::Beside::there).unwrap_or_default();
        all.extend(more.into_iter().filter(|id| !all.contains(id)).collect::<Vec<_>>());
        Ok(all)
    }

    /// The same by a list of all programs that somebody has just made.
    pub(crate) fn sees(&self, procs: &[runs::Proc]) -> io::Result<Vec<u32>> {
        let mut all = self.in_job()?;
        if let Some(it) = self.beside().filter(|_| !procs.is_empty()) {
            let more = it.sees(procs);
            all.extend(more.iter().map(|it| it.id).filter(|id| !all.contains(id)).collect::<Vec<_>>());
        }
        Ok(all)
    }

    fn in_job(&self) -> io::Result<Vec<u32>> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::ERROR_MORE_DATA, System::JobObjects::*};
        // Two DWORDs followed by an array of ULONG_PTRs. Ask again if the job grew.
        let header = 8 / size_of::<usize>();
        let mut buf = vec![0usize; header + 32];
        loop {
            // SAFETY: aligned storage for the header and all the ids, with the size in bytes.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicProcessIdList,
                    buf.as_mut_ptr().cast(),
                    size_of_val(buf.as_slice()) as u32,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                return Ok(buf[header..].iter().copied().take_while(|id| *id != 0).map(|id| id as u32).collect());
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_MORE_DATA as i32) || buf.len() > 1 << 20 {
                return Err(error);
            }
            buf = vec![0; buf.len() * 2];
        }
    }

    /// The program itself, by its number.
    pub fn program(&self) -> Option<u32> {
        self.1
    }

    fn end(&self) {
        // Once: from then on nothing new begins.
        if !self.2.swap(true, std::sync::atomic::Ordering::AcqRel) {
            self.end_all();
        }
    }

    pub(crate) fn end_all(&self) {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: the job is open as long as `self`.
        unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0.as_raw_handle(), 1) };
        self.beside().iter().for_each(|it| it.end());
    }

    pub(crate) fn is_ended(&self) -> bool {
        self.2.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Nothing: a job has each of its members until that is gone.
    pub(crate) fn ended(&self) -> Vec<u32> {
        vec![]
    }

    fn is_over(&self) -> bool {
        self.members().is_ok_and(|all| all.is_empty())
    }

    /// Whether this program is in the job itself, so that it ends with the last handle of that.
    pub(crate) fn has(&self, program: &std::os::windows::io::OwnedHandle) -> bool {
        use std::os::windows::io::AsRawHandle;
        let mut is = 0;
        // SAFETY: both are open, and the answer goes into a local.
        let said = unsafe {
            windows_sys::Win32::System::JobObjects::IsProcessInJob(
                program.as_raw_handle(),
                self.0.as_raw_handle(),
                &raw mut is,
            )
        };
        said != 0 && is != 0
    }
}

/// The program and everything it started. Agents give their commands a group of their own, so the group is not enough.
/// The second: what was ended with it, once it was.
#[cfg(unix)]
pub struct Tree(i32, std::sync::OnceLock<Vec<runs::Proc>>, Option<i64>);

#[cfg(unix)]
impl Tree {
    fn of(child: &tokio::process::Child) -> io::Result<Self> {
        let id = child.id().ok_or_else(|| io::Error::other("it ended at once"))?;
        Ok(Self(id as i32, Default::default(), runs::born(id)))
    }

    fn asked(child: &tokio::process::Child) -> io::Result<Self> {
        Self::of(child)
    }

    pub fn apart(child: &tokio::process::Child) -> io::Result<Self> {
        Self::of(child)
    }

    pub fn program(&self) -> Option<u32> {
        Some(self.0 as u32)
    }

    pub fn members(&self) -> io::Result<Vec<u32>> {
        runs::under(self.0 as u32, self.2).ok_or_else(|| io::Error::other("Could not list running commands."))
    }

    pub fn born(&self) -> Option<i64> {
        self.2
    }

    /// Only once: later the number may belong to someone else, and by now it can as well.
    fn end(&self) {
        if self.is_ended() {
            return;
        }
        let theirs = runs::born(self.0 as u32).is_some_and(|it| Some(it) != self.2);
        let all = if theirs { vec![] } else { runs::whole(self.0 as u32, self.2) };
        let below: Vec<_> = all.iter().map(|it| it.id as i32).filter(|id| *id != self.0).collect();
        if self.1.set(all).is_err() || theirs {
            return;
        }
        // SAFETY: the group is the child's own, made when it started.
        unsafe {
            libc::killpg(self.0, libc::SIGKILL);
            below.iter().for_each(|id| _ = libc::kill(*id, libc::SIGKILL));
        }
    }

    pub(crate) fn is_ended(&self) -> bool {
        self.1.get().is_some()
    }

    pub(crate) fn ended(&self) -> Vec<u32> {
        self.1.get().into_iter().flatten().map(|it| it.id).collect()
    }

    fn is_over(&self) -> bool {
        self.1.get().is_none_or(|all| all.iter().all(runs::is_over))
    }
}

#[cfg(all(test, windows))]
mod store_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// One did, and what the person tells their agents came into a log.
    #[test]
    fn a_test_never_gets_the_persons_own_folder_of_an_agent() {
        let own = || home_of(None, "NOVA_NO_SUCH_WORD", ".codex");
        assert!(std::panic::catch_unwind(own).is_err());
        lives_in("/nowhere".into());
        assert_eq!(own(), Some("/nowhere/.codex".into()));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_got_the_number_of_an_agent_is_not_ended_with_it() {
        use std::os::unix::process::CommandExt;
        let mut theirs = std::process::Command::new("/bin/sleep").arg("60").process_group(0).spawn().unwrap();
        let (id, real) = (theirs.id(), runs::born(theirs.id()).unwrap());
        for old in [Some(real - 1), None] {
            Tree(id as i32, Default::default(), old).end();
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(theirs.try_wait().unwrap(), None, "it was ended");
        Tree(id as i32, Default::default(), Some(real)).end();
        assert_eq!(theirs.wait().unwrap().code(), None);
    }

    /// The engine is gone, and all of its ends of the pipes close at once. A program that ends by itself then may not leave
    /// behind what it had started in a group of its own: nobody would know any more whose that was.
    #[cfg(unix)]
    #[tokio::test]
    async fn what_a_program_started_in_a_group_of_its_own_ends_with_the_engine_too() {
        let mut it = Command::new("/bin/bash");
        it.args(["-c", "set -m; sleep 60 & echo $!; read -r _"]).process_group(0);
        let mut program = it.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut said = tokio::io::BufReader::new(program.stdout.take().unwrap());
        let mut id = String::new();
        tokio::io::AsyncBufReadExt::read_line(&mut said, &mut id).await.unwrap();
        program.stdout = Some(said.into_inner());
        let here = watched(&program, None).unwrap();
        let id: u32 = id.trim().parse().unwrap();
        assert!(runs::born(id).is_some());
        drop((program.stdin.take(), program.stdout.take(), program.stderr.take(), here));
        timeout(Duration::from_secs(20), program.wait()).await.unwrap().unwrap();
        for _ in 0..200 {
            if runs::born(id).is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        _ = std::process::Command::new("/bin/kill").args(["-KILL", &id.to_string()]).status();
        panic!("it lives on");
    }

    /// One that starts a command in the moment in which the watch looks what stands below it. Each has a group of its own.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_command_that_begins_while_the_watch_looks_is_not_left_behind() {
        let starts = "set -m; while :; do sleep 60 & echo $! >> \"$0\"; sleep 0.002; done";
        begins_while_the_watch_looks(starts).await;
        // The same from a script that it started, and it only waits for that.
        begins_while_the_watch_looks(&format!("set -m; ({starts}) & wait")).await;
    }

    #[cfg(unix)]
    async fn begins_while_the_watch_looks(starts: &str) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("ids");
        let mut it = Command::new("/bin/bash");
        it.args(["-c", starts]).arg(&file);
        it.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut program = it.spawn().unwrap();
        let here = watched(&program, None).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop((program.stdin.take(), here));
        timeout(Duration::from_secs(20), program.wait()).await.unwrap().unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let ids = std::fs::read_to_string(&file).unwrap();
        let left: Vec<&str> = ids.lines().filter(|id| id.parse().is_ok_and(|id| runs::born(id).is_some())).collect();
        _ = std::process::Command::new("/bin/kill").arg("-KILL").args(&left).status();
        assert!(left.is_empty(), "{} of {} live on", left.len(), ids.lines().count());
    }

    #[test]
    fn a_command_is_found_only_when_it_is_certain_which_one_it_is() {
        let all = |lines: &[&str]| -> Vec<Ran> {
            let root = |id| runs::Proc { id, parent: 1, group: id, born: 0 };
            let ran = |(id, line): (u32, &&str)| Ran { line: vec![(*line).into()], ..Ran::of(root(id)) };
            (1..).zip(lines).map(ran).collect()
        };
        let which =
            |all: &[Ran], target: &str, others: Option<&[&str]>| which(all, target, others).map(|it| it.root.id);
        let shells = all(&["/bin/zsh -c eval 'npm run \"a b\"'", "/bin/zsh -lc python -u server.py"]);
        assert_eq!(which(&shells, "npm run 'a b'", Some(&["python -u server.py"])), Some(1));
        assert_eq!(which(&shells, "python -u server.py", None), Some(2), "its words are enough");
        // The shell went into what it runs, which calls itself otherwise.
        let other = all(&["/opt/Python server.py", "node vite"]);
        assert_eq!(which(&other, "cd x && .venv/bin/python server.py", Some(&["node vite"])), Some(1));
        assert_eq!(which(&other, "cd x && .venv/bin/python server.py", Some(&[])), None, "one of two");
        assert_eq!(which(&other, "cd x && .venv/bin/python server.py", None), None);
        // The same twice.
        assert_eq!(which(&all(&["sleep 60", "sleep 60"]), "sleep 60", Some(&["sleep 60"])), None);
        assert_eq!(
            which(&all(&["sleep 60"]), "sleep 60", Some(&["sleep 60"])),
            None,
            "the other one has just ended, or this"
        );
        assert_eq!(which(&[], "sleep 60", Some(&[])), None);
    }

    /// `type` says the names of its files as complaints. One that was read late stood below the number that decides a goal.
    #[tokio::test]
    async fn what_a_command_says_and_complains_of_stands_in_the_order_in_which_it_came() {
        let place = tempfile::tempdir().unwrap();
        let line = "echo one&& echo two>&2&& echo three&& echo four>&2&& echo 5&& echo over> over";
        // Nobody reads before all of it is said.
        let holds = async {
            let until = Instant::now() + LOOK;
            while !place.path().join("over").exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let (came, ()) = tokio::join!(by_shell(line, place.path()), holds);
        let (said, code) = came.unwrap();
        assert_eq!((said.split_whitespace().collect(), code), (vec!["one", "two", "three", "four", "5"], Some(0)));
    }

    /// Somebody just installed it, and the terminal in which they sign in was started by a program that is older than that.
    #[test]
    fn a_program_that_no_terminal_knows_yet_is_typed_with_its_whole_path() {
        let place = tempfile::tempdir().unwrap();
        let [known, fresh, spaced] = ["known", "fresh", "two words"].map(|name| place.path().join(name));
        let name = if cfg!(windows) { "tool.exe" } else { "tool" };
        for folder in [&known, &fresh, &spaced] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join(name), "").unwrap();
        }
        let typed = |all: &[&PathBuf]| {
            let all: Vec<PathBuf> = all.iter().map(|it| (*it).clone()).collect();
            typed_in(std::slice::from_ref(&known), &all, Path::new("tool"), "login")
        };
        assert_eq!(typed(&[&known, &fresh]), "", "its name does");
        assert_eq!(typed(&[&fresh]), format!("{} login", fresh.join(name).display()));
        let quoted = format!("\"{}\" login", spaced.join(name).display());
        assert_eq!(typed(&[&spaced]), if cfg!(windows) { format!("& {quoted}") } else { quoted });
        assert_eq!(typed(&[]), "", "one that is not here has nothing to type");
    }

    /// Two of them say so only to a shell that begins after them.
    #[test]
    fn a_program_is_found_where_the_installer_of_its_maker_puts_it() {
        let (home, all) = (env::home_dir().unwrap(), folders());
        for below in [".local/bin", ".grok/bin", ".opencode/bin"] {
            assert!(all.contains(&home.join(below)), "{below}");
        }
        #[cfg(windows)]
        for below in [
            "Programs/OpenAI/Codex/bin",
            "agy/bin",
            "devin/cli/bin",
            "omp",
            "Microsoft/WinGet/Links",
            "Microsoft/WinGet/Packages/Anomaly.OpenCode_Microsoft.Winget.Source_8wekyb3d8bbwe",
        ] {
            assert!(all.contains(&PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()).join(below)), "{below}");
        }
    }

    #[test]
    fn starts_what_an_npm_file_starts_without_a_shell() {
        let folder = env::temp_dir().join(format!("nova-npm-{}", std::process::id()));
        fs::create_dir_all(folder.join("node_modules/tool/bin")).unwrap();
        for file in ["node.exe", "node_modules/tool/bin/tool.exe", "node_modules/tool/bin/tool.js"] {
            fs::write(folder.join(file), "").unwrap();
        }
        let shim = folder.join("tool.cmd");
        fs::write(&shim, "@ECHO off\r\nSET dp0=%~dp0\r\n\"%dp0%\\node_modules/tool/bin/tool.exe\"   %*\r\n").unwrap();
        let exe = real(shim.clone());
        fs::write(
            &shim,
            "IF EXIST \"%dp0%\\node.exe\" (\r\n)\r\n\"%_prog%\"  \"%dp0%\\node_modules/tool/bin/tool.js\" %*",
        )
        .unwrap();
        let script = real(shim.clone());
        fs::write(&shim, "powershell -File x.ps1").unwrap();
        let other = real(shim.clone());
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(exe, Program { path: folder.join("node_modules/tool/bin/tool.exe"), ..Program::default() });
        assert_eq!(
            script,
            Program {
                path: folder.join("node.exe"),
                first: vec![folder.join("node_modules/tool/bin/tool.js")],
                ..Program::default()
            }
        );
        assert_eq!(other, Program { path: shim, ..Program::default() });
    }

    #[test]
    fn a_program_that_the_person_chose_counts_as_long_as_it_is_there() {
        let folder = env::temp_dir().join(format!("nova-chosen-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (name, file) = (Path::new("nova-no-such-program"), folder.join("elsewhere on disk"));
        assert_eq!(find(name), None);
        choose(name, Some(file.clone()));
        assert_eq!(find(name), None, "nothing is there yet");
        fs::write(&file, "").unwrap();
        let quoted = format!("\"{}\" login", file.display());
        assert_eq!(typed(name, "login"), if cfg!(windows) { format!("& {quoted}") } else { quoted });
        assert_eq!(find(name), Some(Program { path: file, ..Program::default() }));
        choose(name, None);
        assert_eq!(find(name), None);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_newest_node_of_nvm_comes_first() {
        let folder = env::temp_dir().join(format!("nova-nvm-{}", std::process::id()));
        for version in ["v9.1.0", "v24.14.0", "v24.2.0"] {
            fs::create_dir_all(folder.join(version)).unwrap();
        }
        let all = of_nvm(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(all, ["v24.14.0", "v24.2.0", "v9.1.0"].map(|version| folder.join(version).join("bin")));
        assert!(of_nvm(&folder).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_an_agent_starts_stands_behind_the_window() {
        let shell = Program { path: "/bin/sh".into(), ..Program::default() };
        let own =
            std::process::Command::new("ps").args(["-o", "nice=", "-p", &std::process::id().to_string()]).output();
        let own: i64 = String::from_utf8(own.unwrap().stdout).unwrap().trim().parse().unwrap();
        // The second shell is started by what Nova started.
        let args = ["-c".to_owned(), "sleep 0.3; sh -c 'ps -o nice= -p $$; :'".to_owned()];
        let mut it = Process::start(&shell, &args, Path::new("/"), &[]).unwrap();
        assert_eq!(it.lines.recv().await.unwrap(), own + 5);
    }

    /// By its place for the disk: its class can also come from whoever runs this test.
    #[cfg(windows)]
    #[tokio::test]
    async fn what_an_agent_starts_stands_behind_the_window() {
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_QUERY_INFORMATION};
        #[link(name = "ntdll")]
        unsafe extern "system" {
            fn NtSetInformationProcess(it: HANDLE, what: i32, value: *const u32, long: u32) -> i32;
            fn NtQueryInformationProcess(it: HANDLE, what: i32, value: *mut u32, long: u32, said: *mut u32) -> i32;
        }
        /// `ProcessIoPriority`. The usual is 2.
        const DISK: i32 = 33;
        // Our own builds stand behind already, and what this starts would, too.
        // SAFETY: this program itself, and the value has the size the call asks for.
        unsafe { NtSetInformationProcess(GetCurrentProcess(), DISK, &2, 4) };
        let shell = Program { path: "cmd.exe".into(), ..Program::default() };
        // PowerShell is started by what Nova started.
        let args = ["/c", "powershell", "-NoProfile", "-Command", "$PID; Start-Sleep 20"].map(str::to_owned);
        let mut it = Process::start(&shell, &args, Path::new("C:/"), &[]).unwrap();
        let id = it.lines.recv().await.unwrap().as_u64().unwrap() as u32;
        let mut disk = 9;
        // SAFETY: the handle is closed, and the value has the size the call asks for.
        unsafe {
            let program = OpenProcess(PROCESS_QUERY_INFORMATION, 0, id);
            NtQueryInformationProcess(program, DISK, &mut disk, 4, std::ptr::null_mut());
            CloseHandle(program);
        }
        assert_eq!(disk, 1);
    }

    #[tokio::test]
    async fn a_line_may_come_in_pieces_but_not_without_end() {
        let (mut write, out) = tokio::io::duplex(64);
        let (into, mut lines) = mpsc::channel(8);
        tokio::spawn(read(out, into, None));
        tokio::spawn(async move {
            for byte in "{\"a\":\"zażółć 🦀\"}\nnot json\n".bytes() {
                write.write_all(&[byte]).await.unwrap();
            }
            let mut long = vec![b' '; LINE + 1];
            long.push(b'\n');
            write.write_all(&long).await.unwrap();
            write.write_all(b"{\"last\":1}").await.unwrap();
        });
        assert_eq!(lines.recv().await.unwrap()["a"], "zażółć 🦀");
        assert_eq!(lines.recv().await.unwrap()["last"], 1);
        assert_eq!(lines.recv().await, None);
    }
}
