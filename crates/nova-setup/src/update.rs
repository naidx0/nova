//! New versions from one place. A list says what there is; it counts only with our own signature, and what it names only
//! when every byte is what the list promised. Nothing about the person is sent: two plain requests for files.
//!
//! The list is a text. Its first line is the signature of everything after it, in hex:
//!
//! ```text
//! 5f0c...e1
//! {"version":"0.3.0","made":1766400000,"files":[{"system":"windows-x86_64","name":"Nova-0.3.0.exe","size":1,"sha256":"..."}]}
//! ```

use crate::{Home, Places, Version, system, trial::step};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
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

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    /// As in `SYSTEM`.
    pub system: String,
    /// A plain name in the same folder as the list. Never another address.
    pub name: String,
    pub size: u64,
    pub sha256: String,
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
        let end = text.iter().position(|b| *b == b'\n').ok_or(No::Signature)?;
        let (signature, list) = (&text[..end], &text[end + 1..]);
        let key = VerifyingKey::from_bytes(&self.key).map_err(|_| No::Signature)?;
        let signature = std::str::from_utf8(signature).ok().and_then(bytes::<64>).ok_or(No::Signature)?;
        key.verify_strict(&[FOR, list].concat(), &Signature::from_bytes(&signature)).map_err(|_| No::Signature)?;
        let list: List = serde_json::from_slice(list).map_err(|_| No::Garbled)?;
        let now = now.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        if list.made > now + AHEAD { Err(No::Later) } else { Ok(list) }
    }

    /// Looks once. When there is a newer version, fetches it slowly and puts it beside the one that runs. Gives the
    /// version that is ready, or nothing when this is the newest.
    pub fn look(&self, home: &Home, get: Get, pause: &dyn Fn(Duration)) -> Result<Option<Version>, No> {
        self.once(home, get, pause, &|_, _| ())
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
        let begun = Cell::new(false);
        let (mut most, mut waits) = (0, 0);
        loop {
            let looked = self.once(home, get, pause, &|version, part| {
                begun.set(true);
                comes(version, part);
            });
            // Whoever reaches nobody at all hears so at once.
            if !begun.get() || !matches!(looked, Err(No::Away(_))) {
                return looked;
            }
            let have = home.fetched();
            if have > most {
                (most, waits) = (have, 0);
            }
            if waits == AGAIN {
                return looked;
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
        let list = self.list(&text, SystemTime::now())?;
        let version: Version = list.version.parse().map_err(|()| No::Garbled)?;
        let now = home.now().map_err(disk)?;
        let mine = now.now.ok_or(No::Disk("Nova is not in its place".into()))?.version;
        if version < mine {
            return Err(No::Older(version));
        }
        if version == mine || now.bad.is_some_and(|bad| bad.version == version) {
            return Ok(None);
        }
        if now.ready.is_some_and(|ready| ready.version >= version) {
            return Ok(now.ready.map(|ready| ready.version));
        }
        let Some(file) = list.files.iter().find(|f| f.system == SYSTEM) else { return Ok(None) };
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
        let sum = bytes::<32>(&file.sha256).ok_or(No::Garbled)?;
        if file.name.is_empty()
            || !file.name.bytes().all(plain)
            || file.name.starts_with('.')
            || file.size == 0
            || file.size > PROGRAM
        {
            return Err(No::Garbled);
        }
        let part = home.fetch(&file.sha256).map_err(disk)?;
        let here = |have: u64| comes(version, u8::try_from(have * 100 / file.size).unwrap_or(100));
        if !self.fetch(home, version, file, &part, get, pause, &here)? {
            return Ok(None);
        }
        // In small pieces: all of it at once was held until the new one was ready.
        let mut came = Sha256::new();
        let size = File::open(&part).and_then(|mut it| io::copy(&mut it, &mut Counts(&mut came))).map_err(disk)?;
        if size != file.size || came.finalize()[..] != sum {
            fs::remove_file(&part).map_err(disk)?;
            return Err(No::Other);
        }
        home.keep(version, &part).map_err(disk)?;
        Ok(home.looks().then_some(version))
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

/// Counts what is written to it.
struct Counts<'a>(&'a mut Sha256);

impl Write for Counts<'_> {
    fn write(&mut self, some: &[u8]) -> io::Result<usize> {
        self.0.update(some);
        Ok(some.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Home {
    /// Where the start of a file waits for the rest. Those of other files go.
    fn fetch(&self, sum: &str) -> io::Result<PathBuf> {
        let folder = self.places.root.join("fetch");
        fs::create_dir_all(&folder)?;
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            if entry.file_name() != *sum {
                system::remove(&entry.path())?;
            }
        }
        Ok(folder.join(sum))
    }

    /// How much of a new version waits for its rest.
    fn fetched(&self) -> u64 {
        let all = fs::read_dir(self.places.root.join("fetch")).into_iter().flatten().flatten();
        all.filter_map(|it| it.metadata().ok()).map(|it| it.len()).sum()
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
        self.places.root.join("stay").try_exists().is_ok_and(|off| !off)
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
