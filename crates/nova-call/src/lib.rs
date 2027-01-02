//! `nova ask`, `new`, `list`, `follow`, `say` and `cancel`: another program at the door of the engine that runs. It has no
//! engine of its own and starts none. What the person let it do is all that it can. With `nova door` the person says in a
//! terminal what they else say in the settings of a window.
//!
//! What it did is on stdout and why something was not done on stderr. With `--json` all of it is on stdout, a line each.

mod door;
mod line;
mod says;
mod words;

use crate::{
    line::{Client, Stop},
    says::Says,
    words::{Does, Hears, Words},
};
use base64::prelude::{BASE64_STANDARD, Engine};
use nova_model::{
    ItemId, NoCode, ThingId,
    door::{Call, Reply, Start, State},
    files,
};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};
use uuid::Uuid;

/// How it ends. A script can go by these.
pub const DONE: u8 = 0;
/// The work of the session failed.
pub const FAILED: u8 = 1;
/// These words make no sense, or name what is not there.
pub const WORDS: u8 = 2;
/// Nova does not run, or its door is closed.
pub const NOBODY: u8 = 3;
/// The person did not allow it, or took it back.
pub const FORBIDDEN: u8 = 4;
/// Somebody stopped the session, or it was cut off.
pub const STOPPED: u8 = 5;
/// Not now. The same can be right later.
pub const LATER: u8 = 6;

/// So much of a file goes at once.
const PIECE: usize = 512 << 10;

pub const HELP: &str = "\
nova ask NAME [--key FILE]           ask the user for a key and save it to FILE, or print it
nova new --agent AGENT WORDS         start a session in this folder
      [--folder FOLDER] [--model MODEL] [--effort EFFORT] [--name NAME] [--file FILE]...
nova list                            list the sessions this program started
nova follow ID                       show what a session does until it finishes
nova say ID WORDS [--file FILE]...   send a message. --now: add it to the running task
nova cancel ID                       stop a session

new and say: --follow shows progress, --wait only the final answer. Use - as WORDS to read from stdin.
All: --json prints one line of JSON per entry, --key FILE or NOVA_KEY sets the key, --data FOLDER uses another Nova's data.

For you, in your own terminal:
nova door                            list connected programs, their last activity and new requests
nova door open | close               allow other programs to connect, or block them all
nova door yes DIGITS [--may ask]     allow the program that shows these digits: read, ask, auto or all
nova door no DIGITS                  don't allow it
nova door may NAME ask               change what a connected program can do
nova door end NAME                   remove a program's access

Exit codes: 0 done, 1 failed, 2 invalid command, 3 Nova isn't running or blocks other programs, 4 not allowed,
5 stopped, 6 try again later.";

/// Whether this first word is one for here.
pub fn is_call(word: &str) -> bool {
    ["ask", "new", "list", "follow", "say", "cancel", "door"].contains(&word)
}

/// `folder`: where the engine keeps its work when the words name no other.
pub fn program(args: impl Iterator<Item = String>, folder: Option<PathBuf>) -> ExitCode {
    let args: Vec<_> = args.collect();
    if args.iter().any(|it| it == "--help" || it == "-h") {
        println!("{HELP}");
        return DONE.into();
    }
    let mut says = Says::new(args.iter().any(|it| it == "--json"));
    let code = match runs(args, folder, &mut says) {
        Ok(code) => code,
        Err(stop) => {
            says.no(stop.code, &stop.words);
            stop.code
        }
    };
    // Nobody reads any more: what came after that is not known to them.
    if says.is_cut() { STOPPED.into() } else { code.into() }
}

fn runs(args: Vec<String>, folder: Option<PathBuf>, says: &mut Says) -> Result<u8, Stop> {
    let words = Words::of(args).map_err(|words| Stop::new(WORDS, format!("{words} For help: nova new --help")))?;
    let folder = words
        .data
        .clone()
        .or(folder)
        .ok_or_else(|| Stop::new(WORDS, "Can't find Nova's data folder. Set it with --data."))?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| Stop::new(NOBODY, e.to_string()))?
        .block_on(does(words, folder, says))
}

async fn does(words: Words, folder: PathBuf, says: &mut Says) -> Result<u8, Stop> {
    if let Does::Ask { name } = &words.does {
        return asks(&folder, name, words.key.as_deref(), says).await;
    }
    if let Does::Door(it) = &words.does {
        door::does(&folder, it, says).await?;
        return Ok(DONE);
    }
    let mut to = Client::new(folder, key(words.key.as_deref())?);
    match words.does {
        Does::Ask { .. } | Does::Door(_) => {}
        Does::Start { folder, agent, model, effort, name, text, files } => {
            let folder = whole(&folder)?;
            let files = brings(&mut to, Some(&folder), &files).await?;
            let folder = folder.display().to_string();
            let (thing, item) = (ThingId::new(), ItemId::new());
            let start = Start { thing, item, folder, agent, model, effort, name, text: given(text)?, files };
            return said(&mut to, Call::Start(start), words.hears, true, says).await;
        }
        Does::Say { thing, text, files, now } => {
            let files = brings(&mut to, None, &files).await?;
            let call = Call::Say { thing, item: ItemId::new(), text: given(text)?, files, now };
            return said(&mut to, call, words.hears, false, says).await;
        }
        Does::Follow { thing } => return follows(&mut to, thing, 0, Hears::All, says).await,
        Does::List => match to.asks(&Call::List).await? {
            Reply::Sessions(all) => says.sessions(&all),
            other => return Err(Stop::strange(&other)),
        },
        Does::Cancel { thing } => match to.asks(&Call::Stop { thing }).await? {
            Reply::Stops => says.stops(thing),
            other => return Err(Stop::strange(&other)),
        },
    }
    Ok(DONE)
}

async fn said(to: &mut Client, call: Call, hears: Hears, new: bool, says: &mut Says) -> Result<u8, Stop> {
    match to.asks(&call).await? {
        Reply::Said { thing, n } => {
            says.said(thing, new, hears);
            if hears == Hears::Nothing { Ok(DONE) } else { follows(to, thing, n.saturating_sub(1), hears, says).await }
        }
        other => Err(Stop::strange(&other)),
    }
}

async fn follows(to: &mut Client, thing: ThingId, after: u64, hears: Hears, says: &mut Says) -> Result<u8, Stop> {
    let over = to
        .follows(thing, after, |told| {
            says.told(told, hears);
            !says.is_cut()
        })
        .await?;
    let Some(over) = over else { return Ok(STOPPED) };
    says.over(&over, hears);
    Ok(match over.state {
        State::Failed => FAILED,
        State::Stopped => STOPPED,
        _ => DONE,
    })
}

async fn asks(folder: &Path, name: &str, file: Option<&Path>, says: &mut Says) -> Result<u8, Stop> {
    // Before the person is asked: afterwards it would be for nothing.
    if let Some(file) = file {
        may_write(file)?;
    }
    let (name, key) = line::knocks(folder, name, |name, code| says.asks(name, code)).await?;
    let kept = match file {
        Some(file) => keeps(file, &key).map_err(|e| Stop::new(WORDS, format!("{}: {e}", file.display())))?,
        None => false,
    };
    says.key(&name, (!kept).then_some(&key));
    Ok(DONE)
}

const KEYS: &str = "nova_";

/// Only where nothing is yet, or an older key.
fn may_write(file: &Path) -> Result<(), Stop> {
    match fs::read_to_string(file) {
        Ok(was) if was.starts_with(KEYS) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let folder = file.parent().filter(|it| !it.as_os_str().is_empty()).unwrap_or(Path::new("."));
            if folder.is_dir() {
                Ok(())
            } else {
                Err(Stop::new(WORDS, format!("The folder {} doesn't exist.", folder.display())))
            }
        }
        _ => Err(Stop::new(WORDS, format!("{} already exists and isn't a key. Choose another file.", file.display()))),
    }
}

/// For this person alone from its first moment, and whole or not at all.
fn keeps(file: &Path, key: &str) -> io::Result<bool> {
    let mut beside = file.as_os_str().to_owned();
    beside.push(format!(".{}", Uuid::now_v7().simple()));
    let beside = PathBuf::from(beside);
    let mut open = fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let done = open.open(&beside).and_then(|mut it| {
        writeln!(it, "{key}")?;
        it.sync_all()
    });
    done.and_then(|()| fs::rename(&beside, file)).inspect_err(|_| _ = fs::remove_file(&beside))?;
    Ok(true)
}

fn key(file: Option<&Path>) -> Result<String, Stop> {
    let key = match file {
        Some(file) => fs::read_to_string(file).map_err(|e| Stop::new(WORDS, format!("{}: {e}", file.display())))?,
        None => std::env::var("NOVA_KEY").unwrap_or_default(),
    };
    let key = key.trim();
    if !key.is_empty() {
        return Ok(key.into());
    }
    Err(Stop::new(FORBIDDEN, "No key. Get one with `nova ask NAME --key FILE`, then use --key FILE."))
}

/// `-` is what comes on stdin.
fn given(text: String) -> Result<String, Stop> {
    if text != "-" {
        return Ok(text);
    }
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).map_err(|e| Stop::new(WORDS, format!("Couldn't read from stdin: {e}.")))?;
    Ok(text)
}

fn whole(path: &Path) -> Result<PathBuf, Stop> {
    std::path::absolute(path).map_err(|e| Stop::new(WORDS, format!("{}: {e}", path.display())))
}

/// One that is in the project stays where it is. Of any other the session gets a copy.
async fn brings(to: &mut Client, project: Option<&Path>, all: &[PathBuf]) -> Result<Vec<String>, Stop> {
    let mut there = vec![];
    for path in all {
        let path = whole(path)?;
        let word = path.display().to_string();
        let wrong = |e: io::Error| Stop::new(WORDS, format!("{word}: {e}"));
        if project.is_some_and(|project| files::inside(project, &word).is_some()) {
            there.push(word);
            continue;
        }
        let mut file = fs::File::open(&path).map_err(wrong)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (id, mut at, mut piece) = (Uuid::now_v7(), 0, vec![0; PIECE]);
        let copy = loop {
            let n = fills(&mut file, &mut piece).map_err(wrong)?;
            let last = n < PIECE;
            let part = BASE64_STANDARD.encode(&piece[..n]);
            match to.asks(&Call::Bring { id, name: name.clone(), at, piece: part, last }).await? {
                Reply::Brought(Some(path)) => break path,
                Reply::Brought(None) if !last => at += n as u64,
                other => return Err(Stop::strange(&other)),
            }
        };
        there.push(copy);
    }
    Ok(there)
}

fn fills(from: &mut impl Read, room: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < room.len() {
        match from.read(&mut room[n..])? {
            0 => break,
            more => n += more,
        }
    }
    Ok(n)
}

fn code_of(code: NoCode) -> u8 {
    match code {
        NoCode::Forbidden => FORBIDDEN,
        NoCode::Late | NoCode::Failed => LATER,
        NoCode::Missing | NoCode::Clash | NoCode::Invalid => WORDS,
    }
}
