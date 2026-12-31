//! New versions from one place. A list says what there is; it counts only with our own signature, and what it names only
//! when every byte is what the list promised. Nothing about the person is sent: two plain requests for files.
//!
//! The list is a text. Its first line is the signature of everything after it, in hex:
//!
//! ```text
//! 5f0c...e1
//! {"version":"0.3.0","made":1766400000,"files":[{"system":"windows-x86_64","name":"Nova-0.3.0.exe","size":1,"sha256":"..."}]}
//! ```
//!
//! Beside `files` stands `small`: files that make the very same programs of less, of what changed since a version or of all of it
//! packed. Each entry has also `whole`, the sum of the finished program, and `from`, what has to lie here: the `version` by the
//! name of its folder, and the sum of it, `whole`. The smallest that fits is fetched, and when it does not work, for whatever reason, the next larger one. The
//! raw file is the last of them. Nova 0.0.10 and those before it know only `files`, so those stay as they are.

use crate::{Home, Places, Version, now::summed, opens, system, trial::step, whole};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::{
    cell::{Cell, RefCell},
    fmt,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

/// Put before what is signed, so that a signature for something else never counts for a list.
const FOR: &[u8] = b"nova list 1\n";
/// A list is a few hundred bytes, a program some ten million.
const LIST: u64 = 64 << 10;
const PROGRAM: u64 = 1 << 30;
/// How far a list may be ahead of this computer's clock, in seconds.
const AHEAD: u64 = 3600;
/// The first requests fetch this much each, and say how quick the line is. How far it is, is told as often.
const PIECE: u64 = 1 << 20;
const FIRST: u32 = 3;
/// From then on a request fetches what comes in about this time, and then the line is free for a moment for whatever the
/// person does. Each one opens three connections, so on a quick line small pieces were nine tenths waiting. It is far below
/// the minute that one request may take, for a line that becomes slow.
const LASTS: Duration = Duration::from_secs(5);
/// A piece is at most so many times the one before: a small one can come quicker than the line is.
const GROWS: u64 = 8;
const DAY: Duration = Duration::from_secs(24 * 3600);
/// The rest after a small piece. After a larger one it is half as long as that took, for others on the line.
const PAUSE: Duration = Duration::from_millis(400);

/// So often it asks again when the line breaks and nothing more comes, after a second, then two, four and so on.
const AGAIN: u32 = 6;
/// No computer takes so long to make a program of a small file.
const MAKES: Duration = Duration::from_secs(600);
/// With less room than this a disk is full.
const LEAST: u64 = 16 << 20;

/// How much the next request fetches, after one that brought `came` in `took`.
fn next(came: u64, took: Duration) -> u64 {
    let much = u128::from(came) * LASTS.as_millis() / took.as_millis().max(1);
    u64::try_from(much).unwrap_or(u64::MAX).clamp(PIECE, came.saturating_mul(GROWS).max(PIECE))
}

/// Where updates come from, and whose word counts.
#[derive(Clone, Debug)]
pub struct Source {
    /// The folder with the list and the files, ending in `/`.
    pub from: String,
    /// The public half of our key.
    pub key: [u8; 32],
}

#[derive(Debug, Serialize, Deserialize)]
pub struct List {
    pub version: String,
    /// Seconds since 1970.
    pub made: u64,
    pub files: Vec<Entry>,
}

/// What the same list says beside its files, and an older Nova passes over: what makes the same programs of less.
#[derive(Deserialize)]
struct Beside {
    #[serde(default)]
    small: Smalls,
}

/// A file with what changed since another version, or with all of this one, packed.
#[derive(Debug, Deserialize)]
struct Small {
    #[serde(flatten)]
    file: Entry,
    /// What it changes. Nothing when it needs none.
    #[serde(default)]
    from: Option<Old>,
    /// The sum of the finished program: [`whole`]. But for a Mac it is that of the raw file.
    whole: String,
}

#[derive(Debug, Deserialize)]
struct Old {
    /// By the name of its folder.
    version: String,
    /// The sum of the program there: [`whole`]. Somebody may have changed something in it, and then this file is nothing for it.
    whole: String,
}

/// Those that this Nova understands. The list of a later one may say more.
#[derive(Debug, Default)]
struct Smalls(Vec<Small>);

impl<'de> Deserialize<'de> for Smalls {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let all = match serde_json::Value::deserialize(from)? {
            serde_json::Value::Array(all) => all,
            _ => vec![],
        };
        Ok(Self(all.into_iter().filter_map(|it| serde_json::from_value(it).ok()).collect()))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    /// As in `SYSTEM`.
    pub system: String,
    /// A plain name in the same folder as the list. Never another address.
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

impl Entry {
    /// A plain name, a size that a program can have, and a sum.
    fn is_right(&self) -> bool {
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
        !self.name.is_empty()
            && self.name.bytes().all(plain)
            && !self.name.starts_with('.')
            && (1..=PROGRAM).contains(&self.size)
            && bytes::<32>(&self.sha256).is_some()
    }
}

pub const SYSTEM: &str = if cfg!(all(windows, target_arch = "x86_64")) {
    "windows-x86_64"
} else if cfg!(all(windows, target_arch = "aarch64")) {
    "windows-aarch64"
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    "macos-aarch64"
} else if cfg!(target_os = "macos") {
    "macos-x86_64"
} else if cfg!(target_arch = "aarch64") {
    "linux-aarch64"
} else {
    "linux-x86_64"
};

/// Why nothing changed. Each is one line for the person.
#[derive(Debug, PartialEq, Eq)]
pub enum No {
    /// Nobody was there, or the line broke. It goes on another time from where it was.
    Away(String),
    Endless,
    Signature,
    Garbled,
    Later,
    Older(Version),
    Other,
    Full,
    Disk(String),
}

impl fmt::Display for No {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&match self {
            Self::Away(why) => format!("Could not look for a new Nova: {why}."),
            Self::Endless => "The list of new versions does not end. Nothing was taken from it.".into(),
            Self::Signature => {
                "A list of new versions came without Nova's signature. Nothing was taken from it.".into()
            }
            Self::Garbled => "The list of new versions makes no sense. Nothing was taken from it.".into(),
            Self::Later => {
                "The list of new versions is from a later time than this computer's clock. Nothing was taken from it."
                    .into()
            }
            Self::Older(version) => {
                format!("The list of new versions offers Nova {version}, which is older than this one.")
            }
            Self::Other => "What came is not the Nova that was signed. It was thrown away.".into(),
            Self::Full => "A new Nova could not be kept: the disk is full. Nova tries again within the hour.".into(),
            Self::Disk(why) => format!("A new Nova could not be kept: {why}."),
        })
    }
}

fn disk(e: io::Error) -> No {
    if e.kind() == io::ErrorKind::StorageFull { No::Full } else { No::Disk(e.to_string()) }
}

/// What a request brings: whether the server starts where it was asked to, and the bytes.
pub struct Reply {
    pub part: bool,
    pub body: Box<dyn Read>,
}

/// Where new versions come from: the folder with `latest.txt`, ending in `/`, and the public half of the key that signs
/// it, in hex.
const FROM: &str = "https://github.com/naidx0/nova/releases/latest/download/";
const KEY: &str = "5344b17e1db87d1007933d85105b82814d387df5b7cf37011b4391af29f7ac3b";

/// What one look after the other knows of the files, until it is given up.
struct Tries<'a> {
    /// The sums of those that do not work.
    given_up: RefCell<Vec<String>>,
    /// The one that is being fetched. Nothing while not even the list came.
    file: RefCell<Option<String>>,
    /// Whether a larger one would do too.
    larger: Cell<bool>,
    /// How much room the disk has that has this folder.
    room: &'a dyn Fn(&Path) -> Option<u64>,
}

impl Default for Tries<'_> {
    fn default() -> Self {
        Self { given_up: RefCell::default(), file: RefCell::default(), larger: Cell::new(false), room: &system::room }
    }
}

/// Asks for a file, or for `(first, last)` bytes of it.
pub type Get<'a> = &'a dyn Fn(&str, Option<(u64, u64)>) -> Result<Reply, String>;

impl Source {
    /// Nova's own, or in a try what the file `source` beside its work says: the folder, and below it the key.
    pub fn of(home: &Home) -> Option<Self> {
        let said = Places::is_try().then(|| fs::read_to_string(home.places.data.with_file_name("source")).ok());
        let said = said.flatten().unwrap_or_else(|| format!("{FROM}\n{KEY}"));
        let (from, key) = said.trim_end().split_once('\n')?;
        Some(Self { from: from.into(), key: bytes(key)? })
    }

    /// Checks the signature first. Nothing in a list is looked at before that.
    pub fn list(&self, text: &[u8], now: SystemTime) -> Result<List, No> {
        self.lists(text, now).map(|it| it.0)
    }

    fn lists(&self, text: &[u8], now: SystemTime) -> Result<(List, Vec<Small>), No> {
        let end = text.iter().position(|b| *b == b'\n').ok_or(No::Signature)?;
        let (signature, list) = (&text[..end], &text[end + 1..]);
        let key = VerifyingKey::from_bytes(&self.key).map_err(|_| No::Signature)?;
        let signature = std::str::from_utf8(signature).ok().and_then(bytes::<64>).ok_or(No::Signature)?;
        key.verify_strict(&[FOR, list].concat(), &Signature::from_bytes(&signature)).map_err(|_| No::Signature)?;
        let small = serde_json::from_slice(list).map_or_else(|_| vec![], |it: Beside| it.small.0);
        let list: List = serde_json::from_slice(list).map_err(|_| No::Garbled)?;
        let now = now.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if list.made > now + AHEAD { Err(No::Later) } else { Ok((list, small)) }
    }

    /// Looks once. When there is a newer version, fetches it slowly and puts it beside the one that runs. Gives the
    /// version that is ready, or nothing when this is the newest.
    pub fn look(&self, home: &Home, get: Get, pause: &dyn Fn(Duration)) -> Result<Option<Version>, No> {
        self.once(home, get, pause, &|_, _| (), &Tries::default())
    }

    /// The same, and goes on soon after a break. `comes` hears which version is on its way, and how much of it is here, in
    /// percent.
    pub fn watch(
        &self,
        home: &Home,
        get: Get,
        pause: &dyn Fn(Duration),
        comes: &dyn Fn(Version, u8),
    ) -> Result<Option<Version>, No> {
        let (begun, tries) = (Cell::new(false), Tries::default());
        let comes = |version, part| {
            begun.set(true);
            comes(version, part);
        };
        // The most that was here of one file. Where something on the way knows no parts, each try begins anew.
        let (mut of, mut most, mut waits) = (None, 0, 0);
        loop {
            let looked = self.once(home, get, pause, &comes, &tries);
            // Whoever reaches nobody at all hears so at once.
            if !begun.get() || !matches!(looked, Err(No::Away(_))) {
                return looked;
            }
            let file = tries.file.take();
            if file.is_some() && file != of {
                (of, most, waits) = (file.clone(), 0, 0);
            }
            let have = of.as_ref().map_or(0, |it| home.fetched(it));
            if have > most {
                (most, waits) = (have, 0);
            }
            if waits == AGAIN {
                // Somebody is there, or the list had not come. So it may be this file.
                let Some(file) = file.filter(|_| tries.larger.get()) else { return looked };
                tries.given_up.borrow_mut().push(file);
                continue;
            }
            pause(Duration::from_secs(1 << waits));
            waits += 1;
        }
    }

    fn once(
        &self,
        home: &Home,
        get: Get,
        pause: &dyn Fn(Duration),
        comes: &dyn Fn(Version, u8),
        tries: &Tries,
    ) -> Result<Option<Version>, No> {
        if !home.looks() {
            return Ok(None);
        }
        let mut text = vec![];
        let reply = get(&format!("{}latest.txt", self.from), None).map_err(No::Away)?;
        reply.body.take(LIST + 1).read_to_end(&mut text).map_err(|e| No::Away(e.to_string()))?;
        if text.len() as u64 > LIST {
            return Err(No::Endless);
        }
        let (list, small) = self.lists(&text, SystemTime::now())?;
        let version: Version = list.version.parse().map_err(|()| No::Garbled)?;
        // Two that write into the same file at its end spoil it, and the second finds here what the first one got.
        let _one = home.lock("fetches").map_err(disk)?;
        let now = home.now().map_err(disk)?;
        let mine = now.now.ok_or(No::Disk("Nova is not in its place".into()))?.version;
        if version < mine {
            return Err(No::Older(version));
        }
<<<<<<< the-base
        if version == mine || now.bad.is_some_and(|bad| bad.version == version) {
            // What is begun of it is of no use any more.
            let _ = home.only("");
||||||| b5c282f18e
        if version == mine || now.bad.is_some_and(|bad| bad.version == version) {
=======
        if version == mine || !home.asked && now.bad.is_some_and(|bad| bad.version == version) {
>>>>>>> as-it-was
            return Ok(None);
        }
        if now.ready.is_some_and(|ready| ready.version >= version) {
            return Ok(now.ready.map(|ready| ready.version));
        }
        let Some(raw) = list.files.iter().find(|f| f.system == SYSTEM) else { return Ok(None) };
        let ways = ways(home, &small, raw)?;
        // An earlier look brought it to its place and could not say so any more.
        if let Some(there) = home.has(version, &ways) {
            return kept(home, version, &there);
        }
        fs::create_dir_all(home.places.root.join("fetch")).map_err(disk)?;
        // What is begun goes on, or a small file that does not work would come again and again and throw away what came since.
        let begun = ways.iter().rposition(|it| home.fetched(&it.file.sha256) > 0).unwrap_or(0);
        let given_up = |it: &Way| tries.given_up.borrow().contains(&it.file.sha256);
        let mut next = (begun..ways.len() - 1).find(|it| !given_up(&ways[*it])).unwrap_or(ways.len() - 1);
        loop {
            let way = &ways[next];
            tries.file.replace(Some(way.file.sha256.clone()));
            tries.larger.set(next + 1 < ways.len());
            let why = match self.takes(home, version, way, get, pause, comes, tries) {
                Ok(None) => return Ok(None),
                Ok(Some(program)) => return kept(home, version, &program),
                Err(why) => why,
            };
            next = match why {
                why if next + 1 == ways.len() => return Err(why),
                // It says nothing against the file. Whoever looks again and again finds out whether it ever comes.
                No::Away(why) if !never(&why) => return Err(No::Away(why)),
                No::Full if fits((tries.room)(&home.places.root), home.fetched(&way.file.sha256), raw.size) => {
                    // It asks for the least room: nothing is made of it.
                    ways.len() - 1
                }
                No::Full => return Err(No::Full),
                _ => next + 1,
            };
            tries.given_up.borrow_mut().push(way.file.sha256.clone());
        }
    }

    /// Fetches one file and makes the finished program of it. Nothing when the person said no meanwhile.
    #[allow(clippy::too_many_arguments)]
    fn takes(
        &self,
        home: &Home,
        version: Version,
        way: &Way,
        get: Get,
        pause: &dyn Fn(Duration),
        comes: &dyn Fn(Version, u8),
        tries: &Tries,
    ) -> Result<Option<PathBuf>, No> {
        let file = way.file;
        let part = &home.places.root.join("fetch").join(&file.sha256);
        let here = |have: u64| comes(version, u8::try_from(have * 100 / file.size).unwrap_or(100));
        if !self.fetch(home, version, file, part, get, pause, &here)? {
            return Ok(None);
        }
        let is = |sum: &str, made: io::Result<[u8; 32]>| made.map(|it| Some(it) == bytes(sum)).map_err(disk);
        if fs::metadata(part).map_err(disk)?.len() != file.size || !is(&file.sha256, summed(part))? {
            fs::remove_file(part).map_err(disk)?;
            return Err(No::Other);
        }
        let Some((from, whole_)) = &way.small else { return system::unpack(part).map(Some).map_err(disk) };
        let to = part.with_extension("open");
        let made = opens(part, from.as_deref().unwrap_or(part), &to);
        let program = to.join(system::PROGRAM);
        if made.is_ok() && is(whole_, whole(&program))? {
            return Ok(Some(program));
        }
        // What wrote it says only in words why it could not.
        let full = (tries.room)(&home.places.root).is_some_and(|it| it < LEAST);
        system::remove(&to).map_err(disk)?;
        Err(if made.is_err() && full { No::Full } else { No::Other })
    }

    /// Where a file of this version lies. In the folder of the newest one the rest of it could be of another version, when one
    /// comes out meanwhile.
    fn lies(&self, version: Version, name: &str) -> String {
        match self.from.strip_suffix("/latest/download/") {
            Some(all) => {
                let Version(a, b, c) = version;
                format!("{all}/download/v{a}.{b}.{c}/{name}")
            }
            None => format!("{}{name}", self.from),
        }
    }

    /// Goes on where the last time ended, one piece after another.
    #[allow(clippy::too_many_arguments)]
    fn fetch(
        &self,
        home: &Home,
        version: Version,
        file: &Entry,
        part: &Path,
        get: Get,
        pause: &dyn Fn(Duration),
        here: &dyn Fn(u64),
    ) -> Result<bool, No> {
        let (mut url, newest) = (self.lies(version, &file.name), format!("{}{}", self.from, file.name));
        let (mut much, mut pieces, mut slower) = (PIECE, 0, false);
        while home.looks() {
            let have = fs::metadata(part).map_or(0, |m| m.len());
            if have >= file.size {
                return Ok(true);
            }
            here(have);
            let last = have.saturating_add(much).min(file.size) - 1;
            let began = Instant::now();
            let reply = match get(&url, Some((have, last))) {
                // A release can have another name than its version.
                Err(_) if url != newest => {
                    url.clone_from(&newest);
                    get(&url, Some((have, last)))
                }
                it => it,
            };
            let reply = reply.map_err(No::Away)?;
            step();
            // One that knows no parts sends all of it from the start.
            let (mut to, left) = if reply.part {
                (OpenOptions::new().create(true).append(true).open(part).map_err(disk)?, last + 1 - have)
            } else {
                (File::create(part).map_err(disk)?, file.size)
            };
            let mut body = reply.body.take(left);
            let mut some = vec![0; 64 << 10];
            let mut came = 0;
            let ends = loop {
                let n = match body.read(&mut some) {
                    Ok(0) => break "the line broke".to_owned(),
                    Ok(n) => n,
                    Err(e) => break e.to_string(),
                };
                if came == 0 {
                    // Not before: the line may break here, and what came of another file is all there is.
                    home.only(&file.sha256).map_err(disk)?;
                }
                to.write_all(&some[..n]).map_err(disk)?;
                let before = came / PIECE;
                came += n as u64;
                if came / PIECE > before && came < left {
                    if reply.part {
                        here(have + came);
                    }
                    if !home.looks() {
                        return Ok(false);
                    }
                }
            };
            if came < left {
                // A line that became slow needs more than its minute for a large piece. What came is kept, and once it goes
                // on with a small one.
                if !reply.part || left <= PIECE || came == 0 || std::mem::replace(&mut slower, true) {
                    return Err(No::Away(ends));
                }
                much = PIECE;
                pause(PAUSE);
                continue;
            }
            let took = began.elapsed();
            pieces += 1;
            if pieces >= FIRST {
                much = next(came, took);
            }
            pause(if left > PIECE { PAUSE.max(took / 2) } else { PAUSE });
        }
        Ok(false)
    }
}

/// One file that a new version can be made of.
struct Way<'a> {
    file: &'a Entry,
    /// Of a small one: the folder with the version that it changes, if it needs one, and the sum of the finished program.
    small: Option<(Option<PathBuf>, &'a str)>,
}

/// The files that would do here, the smallest first. The raw one is the last, and needs nothing but itself.
fn ways<'a>(home: &Home, small: &'a [Small], raw: &'a Entry) -> Result<Vec<Way<'a>>, No> {
    if !raw.is_right() {
        return Err(No::Garbled);
    }
    let mut ways = vec![];
    // A Mac's raw file is packed, so its sum is not that of the finished program.
    let sum = |it: &'a Small| if cfg!(target_os = "macos") { &it.whole } else { &raw.sha256 };
    for it in small.iter().filter(|it| it.file.system == SYSTEM && it.file.is_right() && it.file.size < raw.size) {
        let from = match &it.from {
            None => None,
            Some(old) => {
                let Some(id) = home.all().into_iter().find(|id| id.to_string() == old.version) else { continue };
                let there = home.program(id);
                if !whole(&there).is_ok_and(|it| Some(it) == bytes(&old.whole)) {
                    continue;
                }
                there.parent().map(Into::into)
            }
        };
        ways.push(Way { file: &it.file, small: Some((from, sum(it))) });
    }
    ways.sort_by_key(|it| it.file.size);
    ways.push(Way { file: raw, small: None });
    Ok(ways)
}

/// Whether the server said no for good. Asked again it says the same, but for those that mean "later".
fn never(why: &str) -> bool {
    let said = why.strip_prefix("the server says ").and_then(|it| it.parse().ok());
    said.is_some_and(|it: u16| (400..500).contains(&it) && ![408, 425, 429].contains(&it))
}

/// Whether the raw file has room where a small one had too little, once that one is gone. On a Mac it is packed too, and asks
/// for more.
fn fits(room: Option<u64>, small: u64, raw: u64) -> bool {
    cfg!(not(target_os = "macos")) && room.is_some_and(|it| it.saturating_add(small) > raw.saturating_add(LEAST))
}

fn kept(home: &Home, version: Version, program: &Path) -> Result<Option<Version>, No> {
    if !home.keep(version, program).map_err(disk)? {
        return Err(No::Away("it was cleared away while it got ready".into()));
    }
    // What is still open goes with the next one.
    let _ = home.only("");
    Ok(home.looks().then_some(version))
}

impl Home {
    /// The program of this version that lies in its place already and is whole.
    fn has(&self, version: Version, ways: &[Way]) -> Option<PathBuf> {
        let raw = ways.last().filter(|_| cfg!(not(target_os = "macos"))).map(|it| &*it.file.sha256);
        let sum = bytes(ways.iter().find_map(|it| it.small.as_ref().map(|it| it.1)).or(raw)?)?;
        let there = self.all().into_iter().filter(|it| it.version == version).map(|it| self.program(it));
        there.into_iter().find(|it| whole(it).is_ok_and(|it| it == sum))
    }

    /// What was begun of all other files goes.
    fn only(&self, sum: &str) -> io::Result<()> {
        for entry in fs::read_dir(self.places.root.join("fetch")).into_iter().flatten() {
            let entry = entry?;
            if entry.file_name() != *sum {
                system::remove(&entry.path())?;
            }
        }
        Ok(())
    }

    /// What broke off while a program was made goes. The start of a file stays, for it goes on there, unless nobody wants it.
    pub(crate) fn tidies(&self) {
        // Another Nova may be making it right now.
        let new = |it: &fs::Metadata| it.modified().is_ok_and(|it| it.elapsed().is_ok_and(|it| it < MAKES));
        for entry in fs::read_dir(self.places.root.join("fetch")).into_iter().flatten().flatten() {
            let begun = entry.file_name().to_str().and_then(bytes::<32>).is_some();
            let stays = if begun { self.looks() } else { entry.metadata().is_ok_and(|it| new(&it)) };
            if !stays {
                let _ = system::remove(&entry.path());
            }
        }
    }

    /// How much of this file waits for its rest.
    fn fetched(&self, sum: &str) -> u64 {
        fs::metadata(self.places.root.join("fetch").join(sum)).map_or(0, |it| it.len())
    }

    /// Whether nothing of what was offered could be taken for a whole day. `refused`: so it was just now.
    pub fn refused(&self, refused: bool, now: SystemTime) -> bool {
        let file = self.places.root.join("refused");
        if !refused {
            let _ = fs::remove_file(file);
            return false;
        }
        let now = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let since = fs::read_to_string(&file).ok().and_then(|it| it.parse().ok()).map(Duration::from_secs);
        // A clock that was set back begins the day anew.
        let Some(since) = since.filter(|it| *it <= now) else {
            let _ = fs::write(file, now.as_secs().to_string());
            return false;
        };
        now - since >= DAY
    }

    /// The person can say that Nova should not look for new versions.
    pub fn looks(&self) -> bool {
        self.asked || self.places.root.join("stay").try_exists().is_ok_and(|off| !off)
    }

    pub fn look_or_not(&self, looks: bool) -> io::Result<()> {
        let file = self.places.root.join("stay");
        if looks { system::remove(&file) } else { File::create(file).map(|_| ()) }
    }
}

/// `N` bytes in hex.
pub fn bytes<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let hex = hex.trim().as_bytes();
    if hex.len() != 2 * N || !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut all = [0; N];
    for (to, two) in all.iter_mut().zip(hex.chunks(2)) {
        *to = u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok()?;
    }
    Some(all)
}

/// The list as it is put into the world. The key comes from who calls, and is kept nowhere.
pub fn signed(list: &[u8], key: &[u8; 32]) -> Vec<u8> {
    use ed25519_dalek::{Signer, SigningKey};
    let signature = SigningKey::from_bytes(key).sign(&[FOR, list].concat());
    let hex: String = signature.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    [hex.as_bytes(), b"\n", list].concat()
}

pub fn public(key: &[u8; 32]) -> [u8; 32] {
    ed25519_dalek::SigningKey::from_bytes(key).verifying_key().to_bytes()
}

#[test]
fn a_piece_is_what_comes_in_five_seconds_and_never_less_than_the_first() {
    let sec = Duration::from_secs;
    assert_eq!(next(PIECE, sec(1)), 5 * PIECE);
    assert_eq!(next(5 * PIECE, sec(5)), 5 * PIECE);
    assert_eq!(next(PIECE, sec(20)), PIECE, "a slow line keeps the small ones");
    assert_eq!(next(40 * PIECE, sec(50)), 4 * PIECE, "one that became slow gets smaller ones");
    assert_eq!(next(PIECE, Duration::ZERO), 8 * PIECE, "a small one can come quicker than the line is");
    // The last bytes of a file, or what was left of a piece.
    assert_eq!(next(10, sec(1)), PIECE);
}

#[test]
fn a_server_that_says_no_for_good_is_not_asked_again() {
    assert!([400, 403, 404, 410, 416].iter().all(|it| never(&format!("the server says {it}"))));
    assert!([408, 425, 429, 500, 503].iter().all(|it| !never(&format!("the server says {it}"))));
    assert!(!never("the line broke"));
}

/// Of a small file a whole program is made beside it, and of the raw one nothing.
#[test]
fn on_a_full_disk_the_raw_file_comes_only_where_it_has_room() {
    let mb = |it: u64| it << 20;
    let raw = cfg!(not(target_os = "macos"));
    assert_eq!(fits(Some(mb(150)), mb(50), mb(170)), raw);
    assert!(!fits(Some(mb(130)), mb(50), mb(170)), "not to the last byte");
    assert!(!fits(Some(mb(10)), mb(50), mb(170)));
    assert!(!fits(None, mb(50), mb(170)), "nobody knows how much there is");
}

/// It says that the disk is full and not that the file is wrong, keeps what came, and takes the raw file where that has room.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_disk_that_gets_full_while_a_small_file_is_opened_costs_no_download() {
    use sha2::{Digest, Sha256};
    let mb = |it: u64| Some(it << 20);
    for (rooms, came, asks) in [
        ([mb(1), mb(1)], Err(No::Full), &["small"][..]),
        ([mb(1), mb(400)], Ok(Some(Version(0, 3, 0))), &["small", "raw"]),
        // The disk has room, so the file is wrong.
        ([mb(400), mb(400)], Ok(Some(Version(0, 3, 0))), &["small", "raw"]),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let home = Home::new(Places::in_folder(temp.path().join("it")));
        let first = temp.path().join("first");
        fs::write(&first, "a Nova").unwrap();
        home.bring(&first, Version(0, 2, 0)).unwrap();
        let sum = |it: &[u8]| crate::hex(&Sha256::digest(it));
        let (raw, small) = (b"the next Nova, all of it", b"nothing to open");
        let list = serde_json::json!({"version": "0.3.0", "made": 0,
            "files": [{"system": SYSTEM, "name": "raw", "size": raw.len(), "sha256": sum(raw)}],
            "small": [{"system": SYSTEM, "name": "small", "size": small.len(), "sha256": sum(small), "whole": sum(raw)}]});
        let list = signed(list.to_string().as_bytes(), &[7; 32]);
        let asked = RefCell::new(vec![]);
        let get = |url: &str, _: Option<(u64, u64)>| {
            let bytes = match url {
                "latest.txt" => list.clone(),
                "raw" => raw.to_vec(),
                _ => small.to_vec(),
            };
            asked.borrow_mut().push(url.to_owned());
            Ok(Reply { part: false, body: Box::new(io::Cursor::new(bytes)) })
        };
        let at = Cell::new(0);
        let room = |_: &Path| rooms[at.replace(at.get() + 1).min(1)];
        let tries = Tries { room: &room, ..Tries::default() };
        let source = Source { from: String::new(), key: public(&[7; 32]) };
        assert_eq!(source.once(&home, &get, &|_| (), &|_, _| (), &tries), came);
        assert_eq!(asked.borrow()[1..], *asks);
        assert_eq!(home.fetched(&sum(small)), if came.is_err() { small.len() as u64 } else { 0 });
    }
}
