//! A window without a picture: `window <the host's folder> <a folder of its own>`. It shows how a program uses the desk,
//! and the tests kill it. Each line it reads is something the person does; it answers with the line's number, the
//! thread in front and what is in its box once everything that had to be kept is on the disk.
//!
//! `1 new`, `2 type say hello` (`\n` for a new line), `3 send`, `4 go 0` (the first thread of the list), `5 leave`.
#![allow(dead_code)]

use nova_desk::{Desk, Out, Show, Side, Strip, View};
use nova_link::{Local, connect};
use nova_model::{Down, Ms, ThingId, Up};
use std::{
    collections::{BTreeMap, hash_map::RandomState},
    fs::{self, File},
    hash::BuildHasher,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::mpsc,
    time::{Instant, sleep_until},
};

const ROAD: &str = "this computer";
const SOON: Duration = Duration::from_millis(500);

pub struct Window {
    pub desk: Desk,
    folder: PathBuf,
    /// Pieces that are written within a second, and when.
    soon: BTreeMap<String, Option<Vec<u8>>>,
    due: Option<Instant>,
    up: mpsc::UnboundedSender<Up>,
    down: mpsc::Receiver<Down>,
}

pub fn now() -> Ms {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_millis() as Ms)
}

/// Sixteen bytes nobody had before.
fn luck() -> [u8; 16] {
    let one = |n: u8| RandomState::new().hash_one((n, SystemTime::now(), std::process::id())).to_le_bytes();
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&one(0));
    bytes[8..].copy_from_slice(&one(1));
    bytes
}

/// Writes a piece whole or not at all.
fn keep(folder: &Path, name: &str, bytes: Option<&[u8]>, now: bool) -> io::Result<()> {
    let file = folder.join(name);
    let Some(bytes) = bytes else {
        return if file.exists() { fs::remove_file(file) } else { Ok(()) };
    };
    let new = folder.join(format!("{name}.new"));
    let mut writes = File::create(&new)?;
    writes.write_all(bytes)?;
    if now {
        writes.sync_all()?;
    }
    drop(writes);
    fs::rename(new, file)
}

impl Window {
    pub fn open(host: &Path, folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let mut kept = vec![];
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // One that was not finished: the whole one is beside it.
            if !name.ends_with(".new") {
                kept.push((name, fs::read(entry.path())?));
            }
        }
        let (up, down) = connect(Local::of(host)?, "a window without a picture");
        let mut desk = Desk::open(kept, now(), luck());
        desk.link(ROAD);
        Ok(Self { desk, folder: folder.into(), soon: BTreeMap::new(), due: None, up, down })
    }

    /// Does what the desk says, in order. When a piece cannot be written, nothing after it happens.
    pub fn act(&mut self) -> io::Result<Vec<Show>> {
        let mut shows = vec![];
        self.desk.time(now());
        for out in self.desk.take() {
            match out {
                Out::Keep { name, bytes, now: true } => {
                    self.soon.remove(&name);
                    keep(&self.folder, &name, bytes.as_deref(), true)?;
                }
                Out::Keep { name, bytes, now: false } => {
                    self.soon.insert(name, bytes);
                    self.due.get_or_insert(Instant::now() + SOON);
                }
                Out::Say { up, .. } => drop(self.up.send(up)),
                Out::Show(show) => shows.push(show),
            }
        }
        Ok(shows)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.due = None;
        for (name, bytes) in std::mem::take(&mut self.soon) {
            keep(&self.folder, &name, bytes.as_deref(), false)?;
        }
        Ok(())
    }

    /// The next thing the host says. False when the link is gone.
    pub async fn hear(&mut self) -> bool {
        let Some(down) = self.down.recv().await else { return false };
        self.desk.time(now());
        self.desk.hear(ROAD, down);
        true
    }

    pub fn front(&self) -> Option<ThingId> {
        self.desk.front().thing()
    }

    fn does(&mut self, what: &str) {
        let (verb, rest) = what.split_once(' ').unwrap_or((what, ""));
        self.desk.time(now());
        match (verb, self.front()) {
            ("split", _) => drop(self.desk.split(Side::Down)),
            ("new", _) => drop(self.desk.new_tab(Strip::Agent)),
            ("type", Some(thing)) => self.desk.typed(thing, &rest.replace("\\n", "\n")),
            ("send", Some(thing)) => self.desk.send(thing, None),
            ("go", _) => {
                // Under Threads and in the tabs, one after another.
                let tabs: Vec<_> = self.desk.tabs().iter().map(|t| t.id).collect();
                let all = self.desk.threads().len() + tabs.len();
                let n = rest.parse().unwrap_or(0) % all.max(1);
                match n.checked_sub(tabs.len()) {
                    Some(n) => {
                        self.desk.threads().get(n).copied().into_iter().for_each(|t| self.desk.go(View::Thing(t)))
                    }
                    None => self.desk.go_tab(tabs[n]),
                }
            }
            ("leave", _) => self.desk.leave(),
            _ => {}
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let args: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let [host, folder] = &args[..] else { return Err(io::Error::other("window <host folder> <own folder>")) };
    let mut window = Window::open(host, folder)?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        window.act()?;
        let due = window.due.unwrap_or_else(|| Instant::now() + SOON);
        tokio::select! {
            () = sleep_until(due) => window.flush()?,
            line = lines.next_line() => {
                let Some(line) = line? else { return window.flush() };
                let (number, what) = line.split_once(' ').unwrap_or((&line, ""));
                window.does(what);
                window.act()?;
                // The answer says that these words are kept.
                if what.starts_with("type") || what == "leave" {
                    window.flush()?;
                }
                let front = window.front().map(|t| (t, window.desk.paper(t).text.replace('\n', "\\n")));
                println!("{number} {}", front.map(|(t, text)| format!("{t} {text}")).unwrap_or_default());
            }
            more = window.hear() => if !more { return Ok(()) },
        }
    }
}
