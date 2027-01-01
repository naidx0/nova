//! A program on a pseudo terminal of its own: openpty, or ConPTY on Windows. Reading, writing and waiting each block, so
//! each wants its own thread.

use nova_model::terminal::Size;
use std::{ffi::OsString, fs::File, io, path::PathBuf};

mod shells;
#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as system;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as system;

pub use shells::{InShell, shells};
pub use system::{Hold, folder};

/// The system draws the whole screen again after a new size.
pub const REDRAWS: bool = cfg!(windows);

/// What to start.
#[derive(Clone, Debug)]
pub struct Shell {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// As this computer's own terminal starts it: it reads the person's profile.
    pub login: bool,
    pub folder: Option<PathBuf>,
    /// A word for the environment of a command on Windows, and what stands behind it: what it starts is known by that. No shell
    /// has it, for there the person starts things.
    pub word: Option<(&'static str, String)>,
}

pub struct Pty {
    pub output: File,
    pub input: File,
    pub hold: Hold,
    pub wait: Wait,
}

/// Waits for the program, and lets go of its terminal once it has ended.
pub struct Wait(system::Wait);

impl Wait {
    /// The number it ended with. Nothing when a signal ended it.
    pub fn done(self) -> Option<i32> {
        self.0.done()
    }
}

pub fn start(shell: &Shell, size: Size) -> io::Result<Pty> {
    system::start(shell, size)
}

impl Shell {
    /// `named` is a program and what goes after it, or nothing for the one that the person uses.
    pub fn of(named: Option<&str>, folder: Option<PathBuf>) -> Self {
        let folder = folder.filter(|f| f.is_dir()).or_else(std::env::home_dir);
        let Some(named) = named.map(str::trim).filter(|n| !n.is_empty()) else {
            return Self {
                program: system::usual(),
                args: vec![],
                login: cfg!(target_os = "macos"),
                folder,
                word: None,
            };
        };
        let (program, args) = split(named);
        let bash = program.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("bash"));
        // Git's own window starts it like this; without it there is no `ls` in there.
        let login = cfg!(windows) && bash && args.is_empty();
        let args = if login { vec!["--login".into(), "-i".into()] } else { args };
        Self { program, args, login: cfg!(target_os = "macos") && args_empty(named), folder, word: None }
    }

    /// Whether `named` is a shell to type in, and not one command.
    pub fn is_plain(named: Option<&str>) -> bool {
        named.is_none_or(|it| shells::waits(it.trim_end_matches(".exe")))
    }
}

fn args_empty(named: &str) -> bool {
    split(named).1.is_empty()
}

/// A path may have blanks in it: what is a file is not cut.
fn split(named: &str) -> (PathBuf, Vec<OsString>) {
    // The host gives cmd a command, including its own quotes and operators.
    #[cfg(windows)]
    if let Some(command) = named.strip_prefix("cmd /d /c ") {
        return ("cmd".into(), vec!["/d".into(), "/c".into(), command.into()]);
    }
    if PathBuf::from(named).is_file() {
        return (named.into(), vec![]);
    }
    let (mut words, mut quote) = (vec![String::new()], None);
    for c in named.chars() {
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            (' ', None) => words.push(String::new()),
            (c, _) => words.last_mut().unwrap_or_else(|| unreachable!("never empty")).push(c),
        }
    }
    let mut words = words.into_iter().filter(|w| !w.is_empty());
    (words.next().unwrap_or_default().into(), words.map(OsString::from).collect())
}

/// What the program should not think of the terminal that Nova itself was started in.
const NOT_OURS: &[&str] = &[
    "COLUMNS",
    "LINES",
    "TMUX",
    "TMUX_PANE",
    "STY",
    "WINDOW",
    "TERM_SESSION_ID",
    "ITERM_SESSION_ID",
    "ITERM_PROFILE",
    "LC_TERMINAL",
    "LC_TERMINAL_VERSION",
    "KITTY_WINDOW_ID",
    "KITTY_PID",
    "WEZTERM_PANE",
    "WEZTERM_UNIX_SOCKET",
    "ALACRITTY_WINDOW_ID",
    "GHOSTTY_RESOURCES_DIR",
    "VTE_VERSION",
    "WT_SESSION",
    "WT_PROFILE_ID",
    "ConEmuANSI",
    "ConEmuPID",
    "INSIDE_EMACS",
    "VSCODE_INJECTION",
    "SHLVL",
    "OLDPWD",
];

fn ours() -> [(&'static str, &'static str); 4] {
    [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "nova"),
        ("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION")),
    ]
}
