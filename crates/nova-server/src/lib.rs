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
Nova without a window, for a server or a spare computer.

  nova start               start it, and again with each start of this computer
        --keys-in-file     keep its keys in a file, when the key store here is shut
  nova stop                stop it now, until it is started again
  nova status              how it is, what works in it, and where its things lie
  nova pair                connect it to Nova on your own computer
  nova computers           the computers that may use it
  nova forget <computer>   one of them may not any more
  nova log                 what it wrote down
  nova update [--now]      look for a newer one. Now: also when sessions work
  nova updates on|off      whether newer ones come by themselves
  nova off [--work]        take it off. Your work stays, unless you say so";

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
                "Nova does not run as root, because an agent could change all of this computer then. Make a user \
                        for it, sign in as that one and start it there."
                    .into(),
            );
        }
        let places =
            nova_setup::Places::here().ok_or("This user has no home folder, so there is no place for Nova.")?;
        let me = std::env::current_exe().map_err(|e| e.to_string())?;
        let version = nova_setup::Trial::of(&me).map_or_else(
            || env!("CARGO_PKG_VERSION").parse().map_err(|()| "Nova does not know its own version."),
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
            _ => Err(format!("Nova does not know this: {}\n\n{}", words.join(" "), help())),
        }),
    };
    done.unwrap_or_else(|why| {
        eprintln!("{why}");
        ExitCode::FAILURE
    })
}

#[cfg(not(target_os = "linux"))]
pub fn program() -> ExitCode {
    eprintln!("This one is for Linux. On a Mac and on Windows, Nova has its window: open that.");
    ExitCode::FAILURE
}
