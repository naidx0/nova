//! Nova without a window: the engine as a program of an ordinary user on a Linux server, and the few words to drive it.
//! See `docs/server.md`. The program is `main.rs`; all of it is here, so that its tests can have the parts that pretend.
//!
//! The engine runs in this very program (`nova serve`). What keeps it running is the service manager of the person where
//! there is one. Everything that a window does stays with the window: this one never answers a question.

mod keys;
mod lasts;
mod log;
mod off;
mod pair;
mod serve;
mod service;
mod start;
mod status;
mod talk;
mod update;
mod web;

use std::process::ExitCode;

#[cfg(target_os = "linux")]
const HELP: &str = "\
Nova without a window, for a server or spare computer.

  nova start               start Nova, now and whenever this computer starts
        --keys-in-file     store its keys in a file, if the credential store is locked
  nova stop                stop Nova until you start it again
  nova status              show its status, running sessions and where it stores data
  nova pair                connect it to Nova on your own computer
  nova computers           list the computers that have access
  nova forget <computer>   remove a computer's access
  nova log                 show the log
  nova update [--now]      check for updates. --now: don't wait for running sessions
  nova updates on|off      turn automatic updates on or off
  nova off [--work]        uninstall Nova. --work: delete your data too";

/// Commands that other parts of Nova bring along: the first word, their lines in the help, and what does it with all the words
/// after the first. One line here adds one. The words above are taken.
#[cfg(target_os = "linux")]
type More = (&'static str, &'static str, fn(Vec<String>) -> ExitCode);
#[cfg(target_os = "linux")]
const MORE: &[More] = &[
    // The lines of all seven stand together there.
    ("ask", nova_call::HELP, |rest| calls("ask", rest)),
    ("new", "", |rest| calls("new", rest)),
    ("list", "", |rest| calls("list", rest)),
    ("follow", "", |rest| calls("follow", rest)),
    ("say", "", |rest| calls("say", rest)),
    ("cancel", "", |rest| calls("cancel", rest)),
    ("door", "", |rest| calls("door", rest)),
];

/// Another program at the door of the Nova that runs here.
#[cfg(target_os = "linux")]
fn calls(first: &str, rest: Vec<String>) -> ExitCode {
    let folder = nova_setup::Places::here().map(|it| it.data);
    nova_call::program(std::iter::once(first.to_owned()).chain(rest), folder)
}

#[cfg(target_os = "linux")]
fn help() -> String {
    let more = MORE.iter().filter(|(_, lines, _)| !lines.is_empty());
    more.fold(HELP.to_owned(), |all, (_, lines, _)| all + "\n\n" + lines)
}

/// A sentence for the person, which ends the program.
#[cfg(target_os = "linux")]
type Said<T> = Result<T, String>;

/// What every command needs to know of this computer.
#[cfg(target_os = "linux")]
#[derive(Clone)]
struct Nova {
    home: nova_setup::Home,
    /// This program, as it was when it began: another one can lie at its place later.
    me: std::path::PathBuf,
    version: nova_setup::Version,
}

#[cfg(target_os = "linux")]
impl Nova {
    fn here() -> Said<Self> {
        if rustix::process::geteuid().is_root() {
            return Err(
                "Nova can't run as root, because agents could then change anything on this computer. Create a user for it, sign in as that user and start it there."
                    .into(),
            );
        }
        let places = nova_setup::Places::here().ok_or("This user has no home folder, so Nova can't be installed.")?;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let version = nova_setup::Trial::of(&me).map_or_else(
            || env!("CARGO_PKG_VERSION").parse().map_err(|()| "Nova can't read its own version."),
            |it| Ok(it.version),
        )?;
        Ok(Self { home: nova_setup::Home::new(places), me, version })
    }

    /// Where the work lies.
    fn data(&self) -> &std::path::Path {
        &self.home.places.data
    }

    /// There while the person does not want it to run, also after a new start of the computer.
    fn stopped(&self) -> std::path::PathBuf {
        self.data().join("stopped")
    }
}

#[cfg(target_os = "linux")]
pub fn program() -> ExitCode {
    // SAFETY: nothing else runs yet.
    unsafe { nova_first::heard() };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let rest = args.iter().skip(1).cloned();
    let done = match &words[..] {
        // An agent asks for Nova's tools with these.
        ["mcp", ..] => return nova_mcp::program(rest),
        #[cfg(feature = "pretend")]
        ["pretend-server", ..] => return nova_host::program(args.into_iter()),
        // What a program is asked before it counts. This one has nothing to make ready.
        [nova_setup::SHADERS, ..] => return ExitCode::SUCCESS,
        [first, ..] if let Some((_, _, does)) = MORE.iter().find(|it| it.0 == *first) => return does(rest.collect()),
        [] | ["help" | "--help" | "-h"] => {
            println!("{}", help());
            return ExitCode::SUCCESS;
        }
        words => Nova::here().and_then(|nova| match words {
            ["--version" | "version"] => {
                println!("Nova {}", nova.version);
                Ok(ExitCode::SUCCESS)
            }
            ["serve"] => serve::serve(&nova, false),
            ["serve", serve::UNDER] => serve::serve(&nova, true),
            ["serve", service::KEEPS] => service::keeps(&nova),
            ["start"] => start::start(&nova, false),
            ["start", keys::IN_FILE] => start::start(&nova, true),
            ["stop"] => start::stop(&nova),
            ["status"] => status::status(&nova),
            ["pair"] => pair::pair(&nova),
            ["computers"] => pair::computers(&nova),
            ["forget", which] => pair::forget(&nova, which),
            ["log"] => log::show(&nova),
            ["update"] => update::update(&nova, false),
            ["update", "--now"] => update::update(&nova, true),
            [update::BRINGS] => Ok(update::steps(&nova, false)),
            [update::BRINGS, update::PRESSED] => Ok(update::steps(&nova, true)),
            ["updates", "on"] => update::by_itself(&nova, true),
            ["updates", "off"] => update::by_itself(&nova, false),
            ["off", how @ ..] if how.iter().all(|it| ["--work", "--quiet"].contains(it)) => {
                off::off(&nova, how.contains(&"--work"), how.contains(&"--quiet"))
            }
            _ => Err(format!("Unknown command: {}\n\n{}", words.join(" "), help())),
        }),
    };
    done.unwrap_or_else(|why| {
        eprintln!("{why}");
        ExitCode::FAILURE
    })
}

#[cfg(not(target_os = "linux"))]
pub fn program() -> ExitCode {
    eprintln!("This is for Linux. On Mac and Windows, open the Nova app.");
    ExitCode::FAILURE
}
