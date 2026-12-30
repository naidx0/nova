//! The words that this program knows. A word that it does not know opens nothing and installs nothing: whoever types
//! `Nova serve` wants an answer and not a window.

use std::path::Path;

/// What stands there for whoever asks, and for whoever says a word that is none.
const KNOWS: &str = "off [--quiet] [--work], updates [on | off], --data <folder>, --portable, --help, --version. \
With other programs: ask, new, list, follow, say, cancel, door. `nova new --help` says more";

/// Said instead of a window.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Help,
    Version,
    /// The first word that is none.
    Not(String),
}

impl Answer {
    /// Says it, and how the program ends.
    pub fn says(&self) -> u8 {
        #[cfg(windows)]
        console();
        match self {
            Self::Help => println!("Nova opens its window. Words it knows: {KNOWS}"),
            Self::Version => println!(concat!("Nova ", env!("CARGO_PKG_VERSION"))),
            Self::Not(word) => {
                eprintln!("Nova does not know {word:?}. Words it knows: {KNOWS}");
                return 2;
            }
        }
        0
    }
}

/// A program with windows has no console of its own on Windows. One that was started in a console answers there.
#[cfg(windows)]
pub fn console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: this one takes no pointers. Without a console there, nothing changes.
    let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

fn asks(word: &str) -> Option<Answer> {
    match word {
        "--help" | "-h" | "/?" => Some(Answer::Help),
        "--version" | "-V" => Some(Answer::Version),
        _ => None,
    }
}

fn address(word: &str) -> bool {
    let plain = |it: char| it.is_ascii_alphanumeric() || "+-.".contains(it);
    let scheme = word.split_once("://").map(|(scheme, _)| scheme);
    scheme.is_some_and(|it| it.starts_with(|it: char| it.is_ascii_alphabetic()) && it.chars().all(plain))
}

fn numbered(word: &str) -> bool {
    let number = word.strip_prefix("-psn_").filter(|_| cfg!(target_os = "macos"));
    number.is_some_and(|it| it.chars().all(|it| it.is_ascii_digit() || it == '_'))
}

/// How many words at the start of `args` belong to a window. A link, a file and an address come from the system, which
/// always says the whole path. Old Macs number what they open.
fn window(args: &[String]) -> usize {
    let Some(word) = args.first().map(String::as_str) else { return 0 };
    let system = ["--open-url", "--open-file"];
    // One that begins like a flag is said as `./--folder` or `--open-file=--file`.
    let with = 2 * usize::from(args.get(1).is_some_and(|it| !it.starts_with('-')));
    match word {
        "" | "--portable" | "--pretend" | "--exit-after-first-frame" => 1,
        "--data" => with,
        _ if system.contains(&word) => with,
        _ if word.split_once('=').is_some_and(|(flag, _)| system.contains(&flag)) || numbered(word) => 1,
        _ => {
            let link = word.get(..super::LINK.len()).is_some_and(|it| it.eq_ignore_ascii_case(super::LINK));
            usize::from(link || address(word) || Path::new(word).is_absolute())
        }
    }
}

/// Nothing when the program goes on with these words. `inner` says which first words another part of Nova starts it with.
pub fn answer(args: &[String], inner: impl Fn(&str) -> bool) -> Option<Answer> {
    let first = args.first()?.as_str();
    let not = |word: &String| asks(word).unwrap_or_else(|| Answer::Not(word.clone()));
    if inner(first) {
        return args.get(1).and_then(|it| asks(it));
    }
    match first {
        "off" => args[1..].iter().find(|it| !["--quiet", "--work"].contains(&it.as_str())).map(not),
        "updates" => {
            let on = args.get(1).is_some_and(|it| ["on", "off"].contains(&it.as_str()));
            args.get(1 + usize::from(on)).map(not)
        }
        _ => {
            let mut left = args;
            while !left.is_empty() {
                match window(left) {
                    0 => {
                        let wants = ["--data", "--open-url", "--open-file"].contains(&left[0].as_str());
                        let help = left.get(1).filter(|_| wants).and_then(|it| asks(it));
                        return Some(help.unwrap_or_else(|| not(&left[0])));
                    }
                    some => left = &left[some..],
                }
            }
            None
        }
    }
}

/// Whether this program was given nothing to read and nobody to answer, as a Nova opens another one. Whoever types a word
/// waits for an answer.
pub fn unheard() -> bool {
    #[cfg(unix)]
    {
        use std::os::{fd::AsFd, unix::fs::MetadataExt};
        let Ok(null) = std::fs::metadata("/dev/null") else { return false };
        let is = |it: std::io::Result<std::os::fd::OwnedFd>| {
            it.and_then(|it| std::fs::File::from(it).metadata()).is_ok_and(|it| it.rdev() == null.rdev())
        };
        is(std::io::stdin().as_fd().try_clone_to_owned()) && is(std::io::stdout().as_fd().try_clone_to_owned())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE, Storage::FileSystem, System::Console};
        let is = |it: *mut std::ffi::c_void| {
            let (it, mut mode) = (HANDLE(it), Console::CONSOLE_MODE::default());
            // SAFETY: any handle is answered, also none. A console is of the same kind as nothing, and has a mode.
            !it.is_invalid()
                && unsafe { FileSystem::GetFileType(it) } == FileSystem::FILE_TYPE_CHAR
                && unsafe { Console::GetConsoleMode(it, &raw mut mode) }.is_err()
        };
        is(std::io::stdin().as_raw_handle()) && is(std::io::stdout().as_raw_handle())
    }
}

/// Only what a window knows. A Nova from before 0.0.8 opened with any word and hands them on to the version after it,
/// which has to open all the same.
pub fn kept(args: &[String]) -> Vec<String> {
    let (mut all, mut left) = (vec![], args);
    while !left.is_empty() {
        let some = window(left);
        all.extend_from_slice(&left[..some]);
        left = &left[some.max(1)..];
    }
    all
}

/// What the next window of Nova is started with. One that a program drives has many words of its own.
pub fn on(args: Vec<String>) -> Vec<String> {
    if cfg!(feature = "harness") { args } else { kept(&args) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(all: &str) -> Vec<String> {
        all.split_whitespace().map(String::from).collect()
    }

    fn said(all: &str) -> Option<Answer> {
        answer(&words(all), |it| ["host", "mcp", "shaders"].contains(&it))
    }

    #[test]
    fn a_word_that_nova_does_not_know_opens_nothing_and_ends_with_two() {
        for (all, word) in [
            ("serve --help", "serve"),
            ("--serve", "--serve"),
            ("-x", "-x"),
            ("notes.md", "notes.md"),
            ("--portable serve", "serve"),
            ("--data", "--data"),
            ("--data=/a", "--data=/a"),
            ("--data --portable", "--data"),
            ("--open-url --serve", "--open-url"),
            ("--serve://example", "--serve://example"),
            ("://example", "://example"),
            ("-psn_typo", "-psn_typo"),
            ("off --quite", "--quite"),
            ("off now", "now"),
            ("updates of", "of"),
            ("updates off now", "now"),
        ] {
            let no = said(all);
            assert_eq!(no, Some(Answer::Not(word.into())), "{all}");
            assert_eq!(no.unwrap().says(), 2);
        }
    }

    #[test]
    fn help_and_version_answer_and_do_nothing_else() {
        // Asked behind another word, too: `off --help` takes nothing off, and `host --help` starts no engine.
        for all in [
            "--help",
            "-h",
            "--help me",
            "--data --help",
            "--open-file --help",
            "--portable --help",
            "off --help",
            "off --quiet --help",
            "updates --help",
            "host --help",
        ] {
            assert_eq!(said(all), Some(Answer::Help), "{all}");
        }
        for all in ["--version", "-V", "--data --version"] {
            assert_eq!(said(all), Some(Answer::Version), "{all}");
        }
        assert_eq!((Answer::Help.says(), Answer::Version.says()), (0, 0));
    }

    #[test]
    fn what_the_system_and_nova_itself_say_opens_as_before() {
        let file = if cfg!(windows) { r"C:\a\notes.md" } else { "/a/notes.md" };
        let own = [
            "",
            "nova://9f3ab2",
            "NOVA://9f3ab2",
            "https://example.com/a",
            file,
            "--open-url nova://9f3ab2",
            "--open-file=/a/b",
            "--data /a --portable --pretend",
            "off",
            "off --quiet --work",
            "updates",
            "updates on",
            "updates off",
            "host /a --check",
            "mcp /a 12",
            "shaders first",
        ];
        for all in own {
            assert_eq!(said(all), None, "{all}");
        }
        // What an old Mac numbers is a typo anywhere else.
        assert_eq!(said("-psn_0_12345").is_none(), cfg!(target_os = "macos"));
        assert_eq!(answer(&[String::new()], |_| false), None, "a link that is empty");
    }

    #[test]
    fn a_nova_that_another_one_opens_has_nobody_to_answer() {
        use std::process::{Command, Stdio};
        const HERE: &str = "NOVA_TEST_UNHEARD";
        if std::env::var_os(HERE).is_some() {
            std::process::exit(if unheard() { 7 } else { 8 });
        }
        let ends = |reads: Stdio, says: Stdio| {
            let mut run = Command::new(std::env::current_exe().unwrap());
            run.args(["--exact", "--nocapture"]).arg(std::thread::current().name().unwrap()).env(HERE, "1");
            let mut it = run.stdin(reads).stdout(says).stderr(Stdio::null()).spawn().unwrap();
            it.wait().unwrap().code()
        };
        assert_eq!(ends(Stdio::null(), Stdio::null()), Some(7));
        assert_eq!(ends(Stdio::null(), Stdio::piped()), Some(8), "an agent reads what it says");
        assert_eq!(ends(Stdio::piped(), Stdio::null()), Some(8));
    }

    #[test]
    fn words_that_an_older_nova_hands_on_do_not_keep_the_update_from_opening() {
        let kept = |all: &str| super::kept(&words(all)).join(" ");
        assert_eq!(kept("serve --help"), "");
        assert_eq!(kept("serve --data /a -x nova://9f3ab2 --portable off"), "--data /a nova://9f3ab2 --portable");
        assert_eq!(kept("--data"), "");
    }
}
