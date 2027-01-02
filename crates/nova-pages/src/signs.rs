//! Names and passwords of the person. They lie in the key store of the system and nowhere else, on a Mac in a file that
//! only its chip opens. The window hears that one is there and by which name, and never what it is: it goes from the page
//! into the store, and from there back into a page of the same site when the person presses.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use nova_keys::{Key, Keys, Lock, NO_ANSWER, NO_ROOM};
use serde_json::{Value, json};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::look::INSIDE;
use crate::others::Login;
use crate::site_of;
use crate::vault::{self, BY_CODE, BY_HELLO, Own, Ring, VAULT, Vault};

/// A password on its way. It says nothing of itself and leaves nothing behind.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(words: String) -> Self {
        Self(Zeroizing::new(words))
    }

    pub(crate) fn words(&self) -> &str {
        &self.0
    }

    /// As a site can write it, in its page or in an address. Whoever reads one of them knows it. Of a short one only itself
    /// and what an address makes of it: the rest stands by chance in the words of any page.
    pub(crate) fn forms(&self) -> Vec<String> {
        const LEAST: usize = 6;
        let words = self.words();
        let in_address = |lower: bool| -> String {
            words
                .bytes()
                .map(|b| match b {
                    b if b.is_ascii_alphanumeric() || b"-_.~!*'()".contains(&b) => (b as char).to_string(),
                    b if lower => format!("%{b:02x}"),
                    b => format!("%{b:02X}"),
                })
                .collect()
        };
        let mut all = vec![words.to_owned(), in_address(false), in_address(true)];
        if words.chars().count() >= LEAST {
            let html = words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            all.extend([html.replace('"', "&quot;").replace('\'', "&#39;"), html]);
            all.push(words.chars().rev().collect());
            let hex: String = words.bytes().map(|b| format!("{b:02x}")).collect();
            all.extend([hex.to_uppercase(), hex]);
            let whole = BASE64.encode(words);
            all.extend([whole.replace('+', "-").replace('/', "_"), whole]);
            // Behind other words it begins at any of three places, and only what is its own there is always the same.
            for before in 0..3 {
                let bytes = [&b"\0\0"[..before], words.as_bytes()].concat();
                let whole = BASE64.encode(&bytes);
                let (from, to) = ([0, 2, 3][before], bytes.len() * 4 / 3);
                let its = whole[from..to].to_owned();
                all.extend([its.replace('+', "-").replace('/', "_"), its]);
            }
        }
        all.sort();
        all.dedup();
        all
    }

    /// As the last thing that is given to what begins like this. Written down once, in a place that is overwritten.
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    pub(crate) fn goes_into(&self, begins: &str) -> Zeroizing<String> {
        let mut ask = Zeroizing::new(Vec::with_capacity(begins.len() + self.0.len() * 6 + 3));
        ask.extend_from_slice(begins.as_bytes());
        // A `Vec` takes all of it, and a text is never anything else in JSON.
        _ = serde_json::to_writer(&mut *ask, &*self.0);
        ask.push(b')');
        Zeroizing::new(String::from_utf8(std::mem::take(&mut *ask)).unwrap_or_default())
    }

    /// For whoever puts it into the key store.
    pub fn into_words(self) -> Zeroizing<String> {
        self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(hidden)")
    }
}

/// What the system calls the window in which it asks for its person.
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! hello {
    () => {
        "Touch ID"
    };
}
#[cfg(not(target_os = "macos"))]
#[macro_export]
macro_rules! hello {
    () => {
        "Windows Hello"
    };
}
pub const HELLO: &str = hello!();

/// What Windows Hello or Touch ID says when it is asked.
pub enum Hello {
    /// The same each time, and nobody else can say it. What is kept opens with it.
    Signed(Zeroizing<Vec<u8>>),
    /// The person did not set one up here.
    NotThere,
    /// The system did not say whether there is one.
    NoAnswer,
    /// It is there and signs in a way that nothing can be sealed with.
    Unfit,
    /// The person closed it, or it did not know them.
    Closed,
}

#[cfg(any(windows, target_os = "macos"))]
impl Hello {
    /// `there`: whether the system has one. None, when it did not say.
    pub(crate) fn of(there: Option<bool>, asks: impl FnOnce() -> Option<Self>) -> Self {
        match there {
            Some(true) => asks().unwrap_or(Self::Closed),
            Some(false) => Self::NotThere,
            None => Self::NoAnswer,
        }
    }
}

/// What came out when it was asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opened {
    #[default]
    Fine,
    /// It was set up anew since what is there was locked. That stays as it is, and a recovery code opens it.
    Reset,
    /// The same Hello, and yet what locks is not its own: somebody put theirs there, and what was kept since Hello was asked
    /// last opens for them.
    Changed,
}

/// How many there are of what is kept, by how they lie there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Any program of the person can read them.
    pub open: usize,
    pub locked: usize,
    /// Locked for what nothing here opens, though the vault is open. They count in `locked` too.
    pub stuck: usize,
}

/// What came of those that were to be kept together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Took {
    /// Where and for whom one came.
    pub new: Vec<(String, String)>,
    /// Those that were kept here before and open.
    pub here: Vec<(String, String)>,
    /// So many had no room.
    pub lost: usize,
    /// So many were kept here before, and nobody can say now whether they open.
    pub unsure: usize,
    /// Kept here before, and a recovery code may open them. They stay.
    pub coded: Vec<(String, String)>,
}

/// The recovery code of the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// Nothing is locked yet.
    NoVault,
    /// There is none, or the person did not take it.
    Missing,
    Saved,
}

const LOCKED: &str = concat!(hello!(), " couldn't unlock this password. Type it yourself.");
/// It was locked between a yes and what it was for.
const MEANWHILE: &str = "Your passwords were locked again, so nothing was removed.";
const NO_CODE: &str = "This code opens nothing anymore. Make a new one.";
/// For what comes from another computer.
pub const ONLY_LOCKED: &str =
    concat!("This computer can't lock passwords, so nothing was imported. Set up ", hello!(), " first.");
const OTHER: &str = concat!(
    "This password was locked before ",
    hello!(),
    " was reset. Enter your recovery code in Connections, or type the password yourself."
);

/// One entry for each site, with everybody who signs in there, and more where the store takes only so much in one. A site is
/// an origin here: the scheme, the name and the port, so that nothing goes to one that only looks like it. Only what was kept
/// before a site had a lock goes to the same one behind it. Once Windows Hello was asked every password in it is sealed.
/// The names are not: they are shown before anybody asks for a password. Copies of this are the same one.
#[derive(Clone)]
pub struct Logins(Arc<Both>);

struct Both {
    keys: Arc<dyn Keys>,
    /// Since Hello was asked, until the person goes or Nova closes.
    ring: Arc<Place>,
    /// What was said last of the key that opens the lock which lies there: `THERE`, `UNKNOWN` or `GONE`.
    key: AtomicU8,
    /// The system does not tell us when the person goes, so what was opened is for one use.
    deaf: AtomicBool,
    /// Typed at a site while the vault was closed, where that name has one already, and sealed like it.
    lately: Mutex<Vec<(String, String, Vec<u8>)>>,
    /// The person said that they do not have the recovery code.
    no_code: AtomicBool,
}

const THERE: u8 = 0;
const UNKNOWN: u8 = 1;
const GONE: u8 = 2;

/// Where the keys can lie.
type Place = Mutex<Option<Arc<Ring>>>;

/// That of each window.
static PLACES: Mutex<Vec<Weak<Place>>> = Mutex::new(vec![]);
static CLOSINGS: AtomicU64 = AtomicU64::new(0);
/// Who changes an entry reads it first, and nobody else of this Nova does between the two.
static WRITES: Mutex<()> = Mutex::new(());
/// So many sites in one go, for whoever waits meanwhile.
const PIECE: usize = 16;
/// So many that were typed lately.
const LATELY: usize = 20;

fn held<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// Where and for whom one came out of another browser, until the person keeps or forgets it themself. Every window has
    /// its own `Logins` for the same key store, and all windows run here.
    static CAME: RefCell<BTreeSet<(String, String)>> = const { RefCell::new(BTreeSet::new()) };
}

fn is_theirs(origin: &str, name: &str) {
    CAME.with_borrow_mut(|all| all.remove(&(origin.to_owned(), name.to_owned())));
}

/// The person goes: what was opened closes in every window, and where its key lay it is overwritten. The next use asks again.
/// The system says it on any thread, also while a window has its hands full.
pub fn closes() {
    CLOSINGS.fetch_add(1, Ordering::SeqCst);
    held(&PLACES).retain(|it| it.upgrade().map(|it| held(&it).take()).is_some());
}

/// How often that was. A yes from before counts for nothing after it.
pub fn closings() -> u64 {
    CLOSINGS.load(Ordering::SeqCst)
}

/// Before there was a vault the half that seals lay here, and Hello alone opened it. An older Nova still has it so.
const LOCK: &str = "lock";

enum Kept {
    Open(Secret),
    Sealed(Vec<u8>),
    /// On its way from one to the other. Nobody has read back yet that the sealed one is there and opens, so the open one
    /// counts. An older Nova takes it for a sealed one.
    Both(Secret, Vec<u8>),
    /// On its way from an older key to that of the vault. Until the new one was read back the old one counts, also for an
    /// older Nova.
    Turns(Vec<u8>, Vec<u8>),
}

impl Kept {
    fn is_open(&self) -> bool {
        matches!(self, Self::Open(_) | Self::Both(..))
    }

    /// It lies open, or this opens it.
    fn opens(&self, ring: &Ring, place: &str) -> bool {
        let opens = |bytes: &[u8]| ring.open(bytes, place).or_else(|| ring.open_older(bytes, place)).is_some();
        match self {
            Self::Open(_) | Self::Both(..) => true,
            Self::Sealed(bytes) => opens(bytes),
            Self::Turns(old, new) => opens(old) || opens(new),
        }
    }
}

type All = Vec<(String, Kept)>;

/// How one is written down. The open one is not copied for it.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum Line<'a> {
    Open(&'a str),
    Sealed {
        sealed: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        open: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        new: Option<String>,
    },
}

impl<'a> Line<'a> {
    fn of(kept: &'a Kept) -> Self {
        let (sealed, open, new) = match kept {
            Kept::Open(secret) => return Self::Open(secret.words()),
            Kept::Sealed(bytes) => (bytes, None, None),
            Kept::Both(secret, bytes) => (bytes, Some(secret.words()), None),
            Kept::Turns(bytes, new) => (bytes, None, Some(BASE64.encode(new))),
        };
        Self::Sealed { sealed: BASE64.encode(sealed), open, new }
    }
}

fn kept(it: Value) -> Option<Kept> {
    match it {
        Value::String(words) => Some(Kept::Open(Secret::new(words))),
        mut it => {
            let bytes = |it: &Value| BASE64.decode(it.as_str()?).ok();
            let sealed = bytes(&it["sealed"])?;
            Some(match (it["open"].take(), bytes(&it["new"])) {
                (Value::String(words), _) => Kept::Both(Secret::new(words), sealed),
                (_, Some(new)) => Kept::Turns(sealed, new),
                _ => Kept::Sealed(sealed),
            })
        }
    }
}

/// The address that the same site had before it got a lock. What was kept there goes into its page with a lock, as other
/// browsers do it, and never the other way. It only adds: where it opens for nobody, all is as if it were not there.
fn before_its_lock(origin: &str) -> Option<String> {
    let host = origin.strip_prefix("https://").filter(|host| !host.contains(':'))?;
    Some(format!("http://{host}"))
}

/// What is sealed for one opens in no other place.
fn place(origin: &str, name: &str) -> String {
    format!("{origin} {name}")
}

/// All of one site, entry by entry. A name can stand in two of them where something ended in between: then the first one
/// counts, and the other goes with the next that is written there.
#[derive(Default)]
struct Site {
    entries: Vec<All>,
    /// So many lie there now.
    lie: usize,
}

/// What an entry is called. An older Nova reads the first one.
fn entry(origin: &str, n: usize) -> String {
    if n == 0 { origin.into() } else { format!("{origin} {}", n + 1) }
}

fn bytes(all: &All) -> Result<Zeroizing<Vec<u8>>, String> {
    let lines: Vec<_> = all.iter().map(|(name, kept)| (name, Line::of(kept))).collect();
    // Made long enough at once: what grows is copied, and nobody overwrites the place where it lay before. A sign takes six at
    // most when it is written down.
    let long = |kept: &Kept| match kept {
        Kept::Open(secret) => secret.words().len() * 6,
        Kept::Sealed(bytes) => bytes.len() * 2,
        Kept::Both(secret, bytes) => secret.words().len() * 6 + bytes.len() * 2,
        Kept::Turns(bytes, new) => (bytes.len() + new.len()) * 2,
    };
    let most = all.iter().map(|(name, kept)| name.len() * 6 + long(kept) + 64).sum::<usize>() + 2;
    let mut bytes = Zeroizing::new(Vec::with_capacity(most));
    serde_json::to_writer(&mut *bytes, &lines).map_err(|_| NO_ROOM)?;
    debug_assert!(bytes.len() <= most);
    Ok(bytes)
}

impl Site {
    /// Everybody once.
    fn each(&self) -> impl Iterator<Item = &(String, Kept)> {
        let mut seen = BTreeSet::new();
        self.entries.iter().flatten().filter(move |it| seen.insert(&*it.0))
    }

    fn find(self, name: &str) -> Option<Kept> {
        self.entries.into_iter().flatten().find(|it| it.0 == name).map(|it| it.1)
    }

    /// What does not fit into one entry goes on in the next.
    fn fits(&mut self, room: usize) -> Result<(), String> {
        let mut n = 0;
        while n < self.entries.len() {
            while room != usize::MAX && bytes(&self.entries[n])?.len() > room {
                let last = self.entries[n].pop().filter(|_| !self.entries[n].is_empty()).ok_or(NO_ROOM)?;
                if n + 1 == self.entries.len() {
                    self.entries.push(vec![]);
                }
                self.entries[n + 1].insert(0, last);
            }
            n += 1;
        }
        Ok(())
    }

    fn is_untidy(&self) -> bool {
        self.entries.iter().any(Vec::is_empty) || self.each().count() != self.entries.iter().flatten().count()
    }

    /// Nobody stands there twice, and no entry is empty. Whether that was not so.
    fn tidies(&mut self) -> bool {
        let (mut seen, before) = (BTreeSet::new(), self.entries.iter().map(|it| it.len() + 1).sum::<usize>());
        self.entries.iter_mut().for_each(|all| all.retain(|it| seen.insert(it.0.clone())));
        self.entries.retain(|all| !all.is_empty());
        before != self.entries.iter().map(|it| it.len() + 1).sum::<usize>()
    }
}

/// In which order the entries of a site are written, so that whoever reads in between finds everybody.
#[derive(Clone, Copy, PartialEq)]
enum Order {
    /// Something went on into the next one: that is written first.
    Down,
    /// Something came up from there, or went.
    Up,
}

impl Logins {
    pub fn new(keys: Arc<dyn Keys>) -> Self {
        let ring = Arc::default();
        held(&PLACES).push(Arc::downgrade(&ring));
        Self(Arc::new(Both {
            keys,
            ring,
            key: AtomicU8::new(THERE),
            deaf: AtomicBool::new(false),
            lately: Mutex::default(),
            no_code: AtomicBool::new(false),
        }))
    }

    /// For as long as one thing takes: who holds it does not keep it from closing.
    fn ring(&self) -> Option<Arc<Ring>> {
        held(&self.0.ring).clone()
    }

    /// The same, where it is that of the vault which counts. Another Nova of this computer can have begun a new one since this
    /// was opened, and what is kept from then on is locked for that.
    fn ring_now(&self) -> Result<Option<Arc<Ring>>, String> {
        let Some(ring) = self.ring() else { return Ok(None) };
        let vault = self.0.keys.read(VAULT)?.and_then(|bytes| Vault::read(&bytes));
        Ok(vault.is_some_and(|it| it.is_of(&ring.own)).then_some(ring))
    }

    /// What is new is sealed for this. None: it stays open, for nobody could open it again.
    fn lock(&self) -> Result<Option<Lock>, String> {
        if let Some(ring) = self.ring_now()? {
            return Ok(Some(ring.own.lock()));
        }
        match self.0.key.load(Ordering::SeqCst) {
            THERE => self.lock_there(),
            // Then the code opens it, if Hello does not.
            UNKNOWN if self.code() == Code::Saved => self.lock_there(),
            _ => Ok(None),
        }
    }

    /// The half that seals, whether or not anything still opens what it sealed.
    fn lock_there(&self) -> Result<Option<Lock>, String> {
        // One that cannot be read is no reason to write a password down open.
        if let Some(bytes) = self.0.keys.read(VAULT)? {
            return Vault::read(&bytes).and_then(|it| it.lock()).map(Some).ok_or_else(|| NO_ANSWER.into());
        }
        self.0.keys.read(LOCK)?.map(|bytes| Lock::read(&bytes).ok_or_else(|| NO_ANSWER.into())).transpose()
    }

    /// Hello was asked since the person came, so everything opens without another question.
    pub fn is_open(&self) -> bool {
        self.ring().is_some()
    }

    /// Asks the person, for what `opens` wants. `then` is called on another thread.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn asks(&self, then: impl FnOnce(Hello) + Send + 'static) {
        #[cfg(windows)]
        {
            let it = self.clone();
            std::thread::spawn(move || {
                it.hears(crate::hears_them_go());
                crate::win::hello_signs(then);
            });
        }
        #[cfg(target_os = "macos")]
        {
            self.hears(crate::hears_them_go());
            crate::mac::hello_signs(self.0.keys.clone(), then);
        }
    }

    /// Whether what opens the lock is still on this computer. Asks nobody. None: nobody knows. `then` is called on another
    /// thread, and whoever hears it says `locks`.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn hello_holds(&self, then: impl FnOnce(Option<bool>) + Send + 'static) {
        #[cfg(windows)]
        crate::win::hello_holds(then);
        #[cfg(target_os = "macos")]
        crate::mac::hello_holds(self.0.keys.clone(), then);
    }

    /// Whether what opens the lock that lies there is still on this computer. Where it is gone nothing new is sealed for it, and
    /// where nobody knows (None) only what a saved recovery code would open.
    pub fn locks(&self, there: Option<bool>) {
        let key = there.map_or(UNKNOWN, |there| if there { THERE } else { GONE });
        self.0.key.store(key, Ordering::SeqCst);
    }

    /// Whether the system says when the person goes. Until it does, what was opened is for one use.
    pub fn hears(&self, yes: bool) {
        self.0.deaf.store(!yes, Ordering::SeqCst);
    }

    /// What it was opened for is done.
    pub fn was_used(&self) {
        if self.0.deaf.load(Ordering::SeqCst) {
            held(&self.0.ring).take();
        }
    }

    /// What is new can be sealed without asking.
    pub fn can_seal(&self) -> bool {
        matches!(self.lock(), Ok(Some(_)))
    }

    /// Something at this site is not sealed. One that cannot be read says so itself.
    pub fn lies_open(&self, origin: &str) -> bool {
        self.site(origin).is_ok_and(|it| it.each().any(|it| it.1.is_open()))
    }

    /// Each vault that lies there with its place, the one that counts first. One that is no vault is none.
    fn vaults(&self) -> Result<Vec<Option<Vault>>, String> {
        let mut all = vec![];
        while let Some(bytes) = self.0.keys.read(&vault::at(all.len()))? {
            all.push(Vault::read(&bytes));
        }
        Ok(all)
    }

    /// It is there and opens, or it is no vault.
    fn puts_vault(&self, it: &Vault, by: &str, with: &[u8]) -> Result<(), String> {
        self.0.keys.write(VAULT, &it.bytes().ok_or(NO_ROOM)?)?;
        let there = self.0.keys.read(VAULT)?.and_then(|bytes| Vault::read(&bytes)?.opens(by, with));
        there.map(drop).ok_or_else(|| NO_ANSWER.into())
    }

    /// With what Hello signed. What is at these sites is sealed for it with `seals`, when there is time.
    pub fn opens(&self, signed: &[u8], origins: &[String]) -> Result<Opened, String> {
        self.opens_since(signed, origins, closings())
    }

    /// The same, where the person was asked when it had closed so often.
    pub fn opens_since(&self, signed: &[u8], origins: &[String], since: u64) -> Result<Opened, String> {
        let (hello, one) = (Key::of(signed), held(&WRITES));
        let all = self.vaults()?;
        let first = all.first().cloned().flatten();
        let (older, before) = (hello.lock(), self.0.keys.read(LOCK)?);
        let before = before.filter(|it| it.as_slice() != older.bytes());
        let opens = first.as_ref().and_then(|it| Some(it.is_of(&it.opens(BY_HELLO, signed)?)));
        // Its code opened it, or the Hello before, in this window or another one, and now a new Hello does too.
        let known = first.as_ref().and_then(|it| self.rings().find(|ring| it.is_of(&ring.own)));
        let opened = match opens {
            Some(true) => Opened::Fine,
            Some(false) => Opened::Changed,
            None if first.as_ref().is_some_and(|it| it.is_changed(&hello)) => Opened::Changed,
            None if known.is_some() => Opened::Fine,
            _ if !all.is_empty() => Opened::Reset,
            _ if before.is_none() => Opened::Fine,
            _ if self.is_ours(&hello, origins) => Opened::Changed,
            _ => Opened::Reset,
        };
        let mut owns: Vec<_> = all.iter().flatten().filter_map(|it| it.opens(BY_HELLO, signed)).collect();
        let own = match known {
            _ if opens.is_some() => owns.remove(0),
            Some(ring) => ring.own.again(),
            None => Own::new().ok_or(NO_ANSWER)?,
        };
        if opens != Some(true) {
            let stays = opens.is_some() || first.as_ref().is_some_and(|it| it.is_of(&own));
            let mut vault = first.filter(|_| stays).unwrap_or_else(|| Vault::new(&own));
            vault.takes_hello(&own, signed).ok_or(NO_ANSWER)?;
            // What nothing opens now lies behind it and waits for its code.
            if !stays && let Some(it) = self.0.keys.read(VAULT)? {
                self.0.keys.write(&vault::at(all.len()), &it)?;
            }
            self.puts_vault(&vault, BY_HELLO, signed)?;
        }
        drop(one);
        self.locks(Some(true));
        *held(&self.0.ring) = Some(Arc::new(Ring { own, more: vec![hello] }.with(owns)));
        if closings() != since {
            held(&self.0.ring).take();
        }
        Ok(opened)
    }

    /// What is open in any window of this Nova, this one first.
    fn rings(&self) -> impl Iterator<Item = Arc<Ring>> {
        let others: Vec<_> = held(&PLACES).iter().filter_map(Weak::upgrade).collect();
        self.ring().into_iter().chain(others.into_iter().filter_map(|it| held(&it).clone()))
    }

    /// This key sealed something there.
    fn is_ours(&self, key: &Key, origins: &[String]) -> bool {
        origins.iter().filter_map(|origin| Some((origin, self.site(origin).ok()?))).any(|(origin, site)| {
            site.each().any(|(name, kept)| match kept {
                Kept::Open(_) => false,
                Kept::Sealed(bytes) | Kept::Both(_, bytes) | Kept::Turns(bytes, _) => {
                    key.open(bytes, &place(origin, name)).is_some()
                }
            })
        })
    }

    /// What lies open at these sites is sealed, and what an older key sealed is sealed for the vault. It takes its time, so it
    /// is for a thread of its own, and where the vault closes meanwhile it ends. While the vault is closed it only counts.
    pub fn seals(&self, origins: &[String]) -> Counts {
        self.looks(origins).0
    }

    /// The same, and at which of these nothing lies.
    pub fn looks(&self, origins: &[String]) -> (Counts, Vec<String>) {
        let (mut counts, mut empty) = (Counts::default(), vec![]);
        for all in origins.chunks(PIECE) {
            // Each is read right before it is written: another Nova can have kept something there since.
            let _one = held(&WRITES);
            let ring = self.ring_now().ok().flatten();
            let mut each: Vec<_> = all.iter().filter_map(|it| Some((it.clone(), self.site(it).ok()?))).collect();
            if let Some(ring) = &ring {
                each = self.sealed(ring, each);
            }
            for (origin, site) in &each {
                if site.each().next().is_none() {
                    empty.push(origin.clone());
                }
                for (name, kept) in site.each() {
                    if kept.is_open() {
                        counts.open += 1;
                    } else {
                        counts.locked += 1;
                        let stuck = ring.as_ref().is_some_and(|it| !kept.opens(it, &place(origin, name)));
                        counts.stuck += usize::from(stuck);
                    }
                }
            }
        }
        (counts, empty)
    }

    /// The sealed one is written beside the one that is there and read back, and only when it opens the other one goes. So
    /// nothing is lost wherever that ends. Gives all of them as they lie there then.
    fn sealed(&self, ring: &Ring, each: Vec<(String, Site)>) -> Vec<(String, Site)> {
        let (lock, room) = (ring.own.lock(), self.0.keys.room());
        let (mut still, mut new) = (vec![], vec![]);
        for (origin, mut site) in each {
            // Who stands there twice does so until the second time it is written: that is done from the front, so nobody is gone
            // from one place before the other one has them.
            let mut any = site.is_untidy();
            for (name, kept) in site.entries.iter_mut().flatten() {
                let place = place(&origin, name);
                let next = match &*kept {
                    Kept::Open(secret) | Kept::Both(secret, _) => {
                        lock.seal(secret.words().as_bytes(), &place).map(|it| Kept::Both(secret.clone(), it))
                    }
                    Kept::Sealed(old) | Kept::Turns(old, _) if ring.open(old, &place).is_none() => {
                        let words = ring.open_older(old, &place);
                        words.and_then(|it| lock.seal(&it, &place)).map(|new| Kept::Turns(old.clone(), new))
                    }
                    Kept::Turns(old, _) => Some(Kept::Sealed(old.clone())),
                    Kept::Sealed(_) => None,
                };
                if let Some(next) = next {
                    (*kept, any) = (next, true);
                }
            }
            if any && site.fits(room).is_ok() {
                new.push((origin, site));
            } else {
                still.push((origin, None));
            }
        }
        let (lost, _) = self.puts(&new, Order::Down);
        let (mut done, mut rest) = (vec![], vec![]);
        for (n, (origin, _)) in new.into_iter().enumerate() {
            let Some(mut site) = self.site(&origin).ok().filter(|_| !lost.contains(&n)) else {
                still.push((origin, None));
                continue;
            };
            let mut any = site.tidies();
            for (name, kept) in site.entries.iter_mut().flatten() {
                let place = place(&origin, name);
                let opens = match &*kept {
                    Kept::Both(secret, new) => {
                        ring.open(new, &place).is_some_and(|it| *it == secret.words().as_bytes()).then_some(new)
                    }
                    Kept::Turns(old, new) => ring
                        .open(new, &place)
                        .filter(|it| ring.open_older(old, &place).as_ref() == Some(it))
                        .map(|_| new),
                    _ => None,
                };
                if let Some(new) = opens.cloned() {
                    (*kept, any) = (Kept::Sealed(new), true);
                }
            }
            if any { done.push((origin, site)) } else { rest.push((origin, site)) }
        }
        // Where this does not get there both lie there, and the next time begins anew.
        let (lost, _) = self.puts(&done, Order::Up);
        for (n, (origin, site)) in done.into_iter().enumerate() {
            if lost.contains(&n) { still.push((origin, None)) } else { rest.push((origin, site)) }
        }
        // What could not be written lies there as it did.
        let read =
            |(origin, site): (String, Option<Site>)| Some((origin.clone(), site.or_else(|| self.site(&origin).ok())?));
        rest.extend(still.into_iter().filter_map(read));
        rest
    }

    fn site(&self, origin: &str) -> Result<Site, String> {
        let mut site = Site::default();
        let more = self.0.keys.room() != usize::MAX;
        while (site.lie == 0 || more)
            && let Some(bytes) = self.0.keys.read(&entry(origin, site.lie))?
        {
            let all: Vec<(String, Value)> = serde_json::from_slice(&bytes).map_err(|_| NO_ANSWER)?;
            let all = all.into_iter().map(|(name, it)| Some((name, kept(it)?))).collect::<Option<All>>();
            site.entries.push(all.ok_or(NO_ANSWER)?);
            site.lie += 1;
        }
        Ok(site)
    }

    /// Gives those that are not written, by their place, and why, as the store says it. They are as they were, or with
    /// somebody twice.
    fn puts(&self, each: &[(String, Site)], order: Order) -> (Vec<usize>, String) {
        let mut why = None;
        let (mut lost, many) = (BTreeSet::new(), each.iter().map(|it| it.1.entries.len().max(it.1.lie)).max());
        let mut levels: Vec<_> = (0..many.unwrap_or_default()).collect();
        if order == Order::Down {
            levels.reverse();
        }
        for level in levels {
            let (mut which, mut all) = (vec![], vec![]);
            for (n, (origin, site)) in each.iter().enumerate() {
                match site.entries.get(level).map(bytes) {
                    _ if lost.contains(&n) => {}
                    Some(Ok(bytes)) => {
                        which.push(n);
                        all.push((entry(origin, level), bytes));
                    }
                    Some(Err(_)) => _ = lost.insert(n),
                    None => {}
                }
            }
            if !all.is_empty() {
                let not = self.0.keys.write_all(&all).unwrap_or_else(|no| {
                    why.get_or_insert(no);
                    (0..all.len()).collect()
                });
                lost.extend(not.into_iter().filter_map(|n| which.get(n)));
            }
        }
        // The last one first, so that none is left behind one that is gone.
        for (n, (origin, site)) in each.iter().enumerate().filter(|(n, _)| !lost.contains(n)).collect::<Vec<_>>() {
            let gone =
                (site.entries.len()..site.lie).rev().try_for_each(|level| self.0.keys.remove(&entry(origin, level)));
            if let Err(no) = gone {
                why.get_or_insert(no);
                lost.insert(n);
            }
        }
        (lost.into_iter().collect(), why.unwrap_or_else(|| NO_ROOM.into()))
    }

    fn put(&self, origin: &str, site: Site, order: Order) -> Result<Site, String> {
        let all = [(origin.to_owned(), site)];
        let (lost, why) = self.puts(&all, order);
        if !lost.is_empty() {
            return Err(why);
        }
        let [(_, mut site)] = all;
        site.lie = site.entries.len();
        Ok(site)
    }

    /// Who signs in there, the last one that was kept first.
    pub fn names(&self, origin: &str) -> Result<Vec<String>, String> {
        Ok(self.site(origin)?.each().map(|(name, _)| name.clone()).collect())
    }

    /// Who can be filled in at a page of this site: those that were kept there, and then those from before it had a lock.
    pub fn offered(&self, origin: &str) -> Result<Vec<String>, String> {
        let mut all = self.names(origin)?;
        if let Some(before) = before_its_lock(origin) {
            for name in self.names(&before).unwrap_or_default() {
                if !all.contains(&name) {
                    all.push(name);
                }
            }
        }
        Ok(all)
    }

    /// A new one, or another password for one that is there.
    pub fn keep(&self, origin: &str, name: &str, secret: Secret) -> Result<(), String> {
        let _one = held(&WRITES);
        let kept = Self::kept(self.lock()?, origin, name, secret)?;
        self.keeps(origin, name, kept)
    }

    fn keeps(&self, origin: &str, name: &str, kept: Kept) -> Result<(), String> {
        let mut site = self.site(origin)?;
        if site.entries.is_empty() {
            site.entries.push(vec![]);
        }
        site.entries[0].retain(|(other, _)| other != name);
        site.entries[0].insert(0, (name.into(), kept));
        site.fits(self.0.keys.room())?;
        let mut site = self.put(origin, site, Order::Down)?;
        // The one from before stands behind it now, where there is more than one entry. The new one counts already.
        if site.tidies() {
            _ = self.put(origin, site, Order::Up);
        }
        held(&self.0.lately).retain(|it| (&*it.0, &*it.1) != (origin, name));
        is_theirs(origin, name);
        Ok(())
    }

    fn kept(lock: Option<Lock>, origin: &str, name: &str, secret: Secret) -> Result<Kept, String> {
        Ok(match lock {
            Some(lock) => Kept::Sealed(lock.seal(secret.words().as_bytes(), &place(origin, name)).ok_or(NO_ROOM)?),
            None => Kept::Open(secret),
        })
    }

    /// Those of another browser or another computer, in one go. What is kept here already is newer than a file that somebody
    /// saved once, so it stays, but for one that nothing opens any more, no recovery code either. `sealed`: none of them may lie open here. An error: none
    /// of them is kept.
    pub fn keep_all(&self, new: Vec<Login>, sealed: bool) -> Result<Took, String> {
        let _one = held(&WRITES);
        let (lock, ring) = (self.lock()?, self.ring_now()?);
        if sealed && lock.is_none() {
            return Err(ONLY_LOCKED.into());
        }
        let gone = self.0.key.load(Ordering::SeqCst) == GONE;
        let coded = !self.0.no_code.load(Ordering::SeqCst) && self.waits_for_code();
        let (mut each, mut took) = (std::collections::BTreeMap::<String, (Site, bool)>::new(), Took::default());
        for Login { origin, name, secret } in new {
            let all = match each.entry(origin.clone()) {
                std::collections::btree_map::Entry::Occupied(it) => it.into_mut(),
                std::collections::btree_map::Entry::Vacant(it) => it.insert((self.site(&origin)?, false)),
            };
            let opens = all.0.each().find(|(other, _)| *other == name).map(|(_, kept)| match &ring {
                _ if kept.is_open() => Some(true),
                Some(ring) => Some(kept.opens(ring, &place(&origin, &name))),
                None => gone.then_some(false),
            });
            match opens {
                Some(Some(true)) => took.here.push((origin, name)),
                Some(None) => took.unsure += 1,
                Some(Some(false)) if coded => took.coded.push((origin, name)),
                Some(Some(false)) | None => {
                    let kept = Self::kept(lock, &origin, &name, secret)?;
                    if all.0.entries.is_empty() {
                        all.0.entries.push(vec![]);
                    }
                    if let Some(it) = all.0.entries.iter_mut().flatten().find(|it| it.0 == name) {
                        it.1 = kept;
                    } else if let Some(last) = all.0.entries.last_mut() {
                        last.push((name.clone(), kept));
                    }
                    // One that is too long for any entry keeps no other out.
                    let kept = all.0.fits(self.0.keys.room());
                    all.1 |= kept.is_ok();
                    took.new.push((origin, name));
                }
            }
        }
        each.retain(|_, all| all.1);
        let each: Vec<_> = each.into_iter().map(|(origin, all)| (origin, all.0)).collect();
        let (lost, why) = self.puts(&each, Order::Down);
        if !each.is_empty() && lost.len() == each.len() {
            return Err(why);
        }
        let many = took.new.len();
        let there = |(origin, name): &(String, String)| {
            let at = each.iter().position(|it| it.0 == *origin);
            at.is_some_and(|n| !lost.contains(&n) && each[n].1.each().any(|it| it.0 == *name))
        };
        took.new.retain(there);
        took.lost = many - took.new.len();
        Ok(took)
    }

    pub fn forget(&self, origin: &str, name: &str) -> Result<(), String> {
        let _one = held(&WRITES);
        let mut site = self.site(origin)?;
        site.entries.iter_mut().for_each(|all| all.retain(|(other, _)| other != name));
        site.tidies();
        self.put(origin, site, Order::Up)?;
        held(&self.0.lately).retain(|it| (&*it.0, &*it.1) != (origin, name));
        is_theirs(origin, name);
        Ok(())
    }

    /// These can be taken back.
    pub fn came(new: Vec<(String, String)>) {
        CAME.with_borrow_mut(|all| all.extend(new));
    }

    /// Where one lies that can be taken back.
    pub fn came_at() -> Vec<String> {
        CAME.with_borrow(|all| all.iter().map(|it| it.0.clone()).collect())
    }

    /// All that came, but for what the person kept or forgot since then. What does not go now is there for the next try.
    pub fn takes_back(&self) -> Result<(), String> {
        let all = CAME.with_borrow(Clone::clone);
        all.iter().fold(Ok(()), |so_far, (origin, name)| so_far.and(self.forget(origin, name)))
    }

    /// What is written into the page for this name. The error says to the person why nothing is.
    pub(crate) fn secret(&self, origin: &str, name: &str) -> Result<Option<Secret>, String> {
        match (self.own(origin, name)?, before_its_lock(origin)) {
            (None, Some(before)) => self.own(&before, name),
            (own, _) => Ok(own),
        }
    }

    /// What is kept for this very origin.
    pub(crate) fn own(&self, origin: &str, name: &str) -> Result<Option<Secret>, String> {
        let place = place(origin, name);
        let (one, two) = match self.site(origin)?.find(name) {
            None => return Ok(None),
            Some(Kept::Open(secret) | Kept::Both(secret, _)) => return Ok(Some(secret)),
            Some(Kept::Sealed(bytes)) => (bytes, None),
            Some(Kept::Turns(bytes, new)) => (bytes, Some(new)),
        };
        let ring = self.ring().ok_or(LOCKED)?;
        let opens = |bytes: &[u8]| ring.open(bytes, &place).or_else(|| ring.open_older(bytes, &place));
        let words = opens(&one).or_else(|| opens(&two?)).ok_or(OTHER)?;
        let words = std::str::from_utf8(&words).map_err(|_| OTHER)?;
        Ok(Some(Secret::new(words.into())))
    }

    /// Somebody signed in there with this, and the site took it. `None`: nothing is offered, as it is kept already, or nobody
    /// can say yet whether it is another, as the one that is kept is locked: then it waits for `lately`. One from before the
    /// lock that is still sealed is asked about all the same, or a new password would be lost. Else it can be kept, and `true`
    /// where that name has another password until now.
    pub fn can_keep(&self, origin: &str, name: &str, secret: &Secret) -> Option<bool> {
        let kept = match self.own(origin, name) {
            Ok(None) => before_its_lock(origin).and_then(|before| self.own(&before, name).ok()?),
            Ok(own) => own,
            // Nobody opens the one that is there any more.
            Err(why) if why == OTHER => return Some(true),
            Err(why) => {
                if why == LOCKED {
                    self.typed(origin, name, secret);
                }
                return None;
            }
        };
        if kept.as_ref() == Some(secret) { None } else { Some(kept.is_some()) }
    }

    /// Sealed like the others, and in memory only.
    fn typed(&self, origin: &str, name: &str, secret: &Secret) {
        // Also where nobody knows whether its key is there: it may come back.
        let Ok(Some(lock)) = self.lock_there() else { return };
        let Some(sealed) = lock.seal(secret.words().as_bytes(), &place(origin, name)) else { return };
        let mut all = held(&self.0.lately);
        all.retain(|it| (&*it.0, &*it.1) != (origin, name));
        all.push((origin.into(), name.into(), sealed));
        let more = all.len().saturating_sub(LATELY);
        all.drain(..more);
    }

    /// Once the vault is open: what was typed while it was closed and is another password than the one that is kept. The rest of
    /// it goes.
    pub fn lately(&self) -> Vec<Offer> {
        let Some(ring) = self.ring() else { return vec![] };
        let mut all = std::mem::take(&mut *held(&self.0.lately));
        all.retain(|(origin, name, sealed)| {
            let new = ring.open(sealed, &place(origin, name));
            let kept = self.own(origin, name).ok().flatten();
            new.zip(kept).is_some_and(|(new, kept)| *new != kept.words().as_bytes())
        });
        let offers = all.iter().map(|it| Offer { origin: it.0.clone(), name: it.1.clone(), other: true }).collect();
        *held(&self.0.lately) = all;
        offers
    }

    /// The person's answer to one of them. It is sealed already.
    pub fn keeps_lately(&self, offer: &Offer, yes: bool) -> Result<(), String> {
        let at = |it: &(String, String, Vec<u8>)| it.0 == offer.origin && it.1 == offer.name;
        let Some(it) = held(&self.0.lately).iter().find(|it| at(it)).cloned() else { return Ok(()) };
        if yes {
            let _one = held(&WRITES);
            return self.keeps(&it.0, &it.1, Kept::Sealed(it.2));
        }
        held(&self.0.lately).retain(|it| !at(it));
        Ok(())
    }

    // The way back.

    pub fn code(&self) -> Code {
        match self.0.keys.read(VAULT).ok().flatten().and_then(|bytes| Vault::read(&bytes)) {
            None => Code::NoVault,
            Some(it) if it.code() == Some(true) => Code::Saved,
            Some(_) => Code::Missing,
        }
    }

    /// What nothing here opens was locked with a code beside Hello, so that may open it.
    pub fn waits_for_code(&self) -> bool {
        let first = usize::from(self.is_open());
        self.vaults().is_ok_and(|all| all.iter().skip(first).flatten().any(|it| it.code().is_some()))
    }

    /// The person does not have that code, so what it would open makes room for what comes.
    pub fn has_no_code(&self) {
        self.0.no_code.store(true, Ordering::SeqCst);
    }

    /// A new recovery code, for the person alone: nothing of it stays here. It opens the vault from now on, and the one that is
    /// saved does so until this one is. The vault has to be open.
    pub fn new_code(&self) -> Result<Secret, String> {
        let _one = held(&WRITES);
        let ring = self.ring_now()?.ok_or(LOCKED)?;
        let mut vault = self.first_vault().ok_or(NO_ANSWER)?;
        let code = vault::new_code().ok_or(NO_ANSWER)?;
        let with = vault::reads_code(code.words()).ok_or(NO_ANSWER)?;
        vault.takes_code(&ring.own, &with, false).ok_or(NO_ANSWER)?;
        self.puts_vault(&vault, BY_CODE, &with)?;
        Ok(code)
    }

    /// The person has this one. The one they had before opens nothing any more.
    pub fn code_is_saved(&self, code: &str) -> Result<(), String> {
        let _one = held(&WRITES);
        let with = vault::reads_code(code).ok_or(NO_ANSWER)?;
        self.0.no_code.store(false, Ordering::SeqCst);
        let mut vault = self.first_vault().ok_or(NO_ANSWER)?;
        if !vault.code_is_saved(&with) {
            // Others were made and saved since it was shown.
            let ring = self.ring_now()?.ok_or(NO_CODE)?;
            vault.takes_code(&ring.own, &with, false).ok_or(NO_ANSWER)?;
            vault.code_is_saved(&with);
        }
        self.puts_vault(&vault, BY_CODE, &with)
    }

    fn first_vault(&self) -> Option<Vault> {
        Vault::read(&self.0.keys.read(VAULT).ok()??)
    }

    /// It is a code, with no typo in it.
    pub fn is_code(words: &str) -> bool {
        vault::reads_code(words).is_some()
    }

    /// With the recovery code. What it opens stays open as with Hello, and where Hello was asked before, `seals` locks it for
    /// that. The same code opens the vault of now too from then on. `false`: it is another one.
    pub fn recovers(&self, code: &str) -> Result<bool, String> {
        self.recovers_since(code, closings())
    }

    /// The same, where the person was asked when it had closed so often.
    pub fn recovers_since(&self, code: &str, since: u64) -> Result<bool, String> {
        let with = vault::reads_code(code).ok_or(NO_ANSWER)?;
        let one = held(&WRITES);
        let mut owns: Vec<_> = self.vaults()?.iter().flatten().filter_map(|it| it.opens(BY_CODE, &with)).collect();
        if owns.is_empty() {
            return Ok(false);
        }
        let ring = match (held(&self.0.ring).take(), self.first_vault()) {
            (Some(ring), Some(mut vault)) if vault.is_of(&ring.own) => {
                if vault.opens(BY_CODE, &with).is_none() {
                    vault.takes_code(&ring.own, &with, true).ok_or(NO_ANSWER)?;
                    self.puts_vault(&vault, BY_CODE, &with)?;
                }
                // Nobody else holds it for longer than one piece takes.
                let Some(ring) = Arc::into_inner(ring) else { return Err(NO_ANSWER.into()) };
                ring.with(owns)
            }
            _ => {
                let own = owns.remove(0);
                Ring { own, more: vec![] }.with(owns)
            }
        };
        drop(one);
        *held(&self.0.ring) = Some(Arc::new(ring));
        if closings() != since {
            held(&self.0.ring).take();
        }
        Ok(true)
    }

    /// The person gives up what nothing here opens: it goes, and with it what waited for its code. Gives how many went. Without
    /// an open vault all that is locked goes, so that is only for one whose key is gone. `was_open`: so it was when they were
    /// asked. Where it is not so any more nothing goes.
    pub fn gives_up(&self, origins: &[String], was_open: bool) -> Result<usize, String> {
        let _one = held(&WRITES);
        let (ring, first) = (self.ring_now()?, self.first_vault());
        let gone = self.0.key.load(Ordering::SeqCst) == GONE;
        let elsewhere = first.is_some_and(|it| self.rings().any(|ring| it.is_of(&ring.own)));
        if ring.is_some() != was_open || !was_open && (!gone || elsewhere || self.is_open()) {
            return Err(MEANWHILE.into());
        }
        let mut many = 0;
        for origin in origins {
            let Ok(mut site) = self.site(origin) else { continue };
            let before = site.each().count();
            let opens = |name: &str, kept: &Kept| {
                kept.is_open() || ring.as_ref().is_some_and(|it| kept.opens(it, &place(origin, name)))
            };
            site.entries.iter_mut().for_each(|all| all.retain(|(name, kept)| opens(name, kept)));
            site.tidies();
            let went = before - site.each().count();
            if went > 0 {
                self.put(origin, site, Order::Up)?;
                many += went;
            }
        }
        let vaults = self.vaults()?.len();
        let first = usize::from(ring.is_some());
        for n in (first..vaults).rev() {
            self.0.keys.remove(&vault::at(n))?;
        }
        if ring.is_none() {
            self.0.keys.remove(LOCK)?;
        }
        Ok(many)
    }
}

/// A form in which one signs in stands in the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub origin: String,
    /// Those that can be filled in with a press.
    pub names: Vec<String>,
}

/// Somebody signed in, and Nova could keep how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub origin: String,
    pub name: String,
    /// This name is kept already, with another password.
    pub other: bool,
}

/// What the person says of agents and their sign-in at one site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Agents {
    May,
    #[default]
    Ask,
    /// Without a question.
    Never,
}

impl From<bool> for Agents {
    fn from(may: bool) -> Self {
        if may { Self::May } else { Self::Ask }
    }
}

/// Where the person is signed in, and which agents may go there as they do.
#[derive(Default)]
pub struct Sites {
    all: Vec<(String, Agents)>,
    /// What the person answered to one agent, until Nova is closed.
    said: Vec<(Uuid, String, bool)>,
    /// The agents that go to a site as the person because they may do all. It fills only the place of an answer.
    pub freely: Vec<(Uuid, String)>,
}

impl Sites {
    /// A site that is closed to agents now is closed to those too that had a yes of their own. An answer is for the
    /// sign-in that it was given for: with the next one they are asked again.
    pub fn are(&mut self, all: Vec<(String, Agents)>) {
        let at = |all: &[(String, Agents)], site: &str| all.iter().find(|it| it.0 == site).map(|it| it.1);
        self.said.retain(|(_, site, _)| match (at(&self.all, site), at(&all, site)) {
            (_, None) => false,
            (Some(was), Some(now)) if was != now => was == Agents::Never || now == Agents::May,
            _ => true,
        });
        self.all = all;
    }

    pub fn says(&mut self, by: Uuid, site: &str, yes: bool) {
        self.said.retain(|it| (it.0, &*it.1) != (by, site));
        self.said.push((by, site.into(), yes));
    }

    /// A no to this agent does not stand any more.
    pub fn asks_again(&mut self, by: Option<Uuid>, address: &str) {
        let site = site_of(address);
        self.said.retain(|it| it.2 || Some(it.0) != by || Some(&it.1) != site.as_ref());
    }

    /// Nothing for a site of which nobody knows a sign-in.
    pub fn at(&self, address: &str) -> Option<Agents> {
        let site = site_of(address)?;
        self.all.iter().find(|(known, _)| *known == site).map(|(_, open)| *open)
    }

    fn answer(&self, address: &str, by: Option<Uuid>) -> Option<bool> {
        let site = site_of(address)?;
        let said = self.said.iter().find(|it| Some(it.0) == by && it.1 == site).map(|it| it.2);
        let free = || self.freely.iter().any(|it| Some(it.0) == by && it.1 == site);
        said.or_else(|| (self.at(address) == Some(Agents::Ask) && free()).then_some(true))
    }

    /// Whether this agent goes there with the person's sign-in. Nobody does of whom nothing is known (`Page::who`).
    pub fn open(&self, address: &str, by: Option<Uuid>) -> bool {
        let may = |all| all == Agents::May || self.answer(address, by) == Some(true);
        by.is_some() && self.at(address).is_some_and(may)
    }

    /// Where this agent goes with the person's sign-in.
    pub fn open_to(&self, by: Option<Uuid>) -> Vec<String> {
        let all = self.all.iter().map(|it| it.0.clone());
        all.filter(|site| self.open(&format!("https://{site}"), by)).collect()
    }

    /// The person is signed in there and did not say yet whether this agent may use that.
    pub fn unsaid(&self, address: &str, by: Option<Uuid>) -> bool {
        by.is_some() && self.at(address) == Some(Agents::Ask) && self.answer(address, by).is_none()
    }

    /// What an agent hears of whose sign-in it has there.
    pub fn whose(&self, address: &str, by: Option<Uuid>) -> Option<String> {
        self.at(address)?;
        let site = site_of(address)?;
        Some(if self.open(address, by) {
            format!("You are on {site} with the person's own sign-in. Change and send only what they asked for.")
        } else {
            format!(
                "The person is signed in to {site}, and you may not use that. What works without a sign-in goes on. If \
                 the work needs one, hand them this page once: yourTurn(\"why\"). Then they sign in here themself."
            )
        })
    }
}

/// What the page's form was sent with, until it is known whether the site took it.
pub struct Sent {
    pub origin: String,
    pub name: String,
    pub secret: Secret,
    pub at: Instant,
}

/// What came of a sign-in that Nova made for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignedIn {
    In,
    /// Its form is gone, and nothing says whether they are signed in now.
    Sent,
    /// The site said no to the password.
    Refused,
    /// It knows nobody by this name, and asks for one again.
    Unknown,
    /// It asks for a code, which is the person's to enter.
    Code,
}

/// Why it did not come so far. Nothing of what is kept is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// No form to sign in with stands there.
    NoForm,
    /// It asks for more than a name and a password. Nothing was written.
    More,
    /// It asks at another address, and nothing is kept for that one.
    Elsewhere(String),
    /// The page went to another address before anything began there.
    Moved(String),
    /// Its form would send it to another address. Nothing stands there.
    Goes(String),
    /// It is written there, and what the button does, or whether it does anything, nobody but the person can say.
    Press,
    /// It wants to know whether a person is there.
    Robot,
    /// The site said nothing so far.
    Silent,
    /// Nothing is kept for that name any more.
    Missing,
    /// What is kept did not open, and why.
    Locked(String),
    /// The page went, or somebody else has it.
    Closed,
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoForm => f.write_str("There is no sign-in form on this page anymore."),
            Self::More => f.write_str("This form asks for more than a name and a password. Fill in the rest yourself."),
            Self::Goes(_) => f.write_str("This form goes to another address, so nothing was filled in."),
            Self::Elsewhere(at) => write!(f, "The site asks at another address, {at}. Nothing was filled in there."),
            Self::Moved(at) => write!(f, "The page is at another address now, {at}. Nothing was filled in there."),
            Self::Press => f.write_str("Filled in. Press Sign in yourself."),
            Self::Robot => f.write_str("The site wants to check that you're not a robot. Finish it yourself."),
            Self::Silent => f.write_str("The site hasn't answered yet. Check the page."),
            Self::Missing => f.write_str("This password isn't saved anymore."),
            Self::Locked(why) => f.write_str(why),
            Self::Closed => f.write_str("The page was closed or is in use."),
        }
    }
}

/// A sign-in that is on its way.
pub struct Trying {
    /// The very address it is for.
    pub origin: String,
    pub name: String,
    pub secret: Secret,
    /// Counts what Nova's corner was told to do, so that no word of an earlier one is taken for that.
    pub turn: u64,
    /// What was sent last: the password, or only the name. None: nothing yet.
    pub sent: Option<bool>,
    /// The agent that has the page, where it is for one.
    pub by: Option<Uuid>,
    /// Where its page was. It goes back there when nobody was signed in, for the address after that can hold the name.
    pub from: String,
    /// The page begins anew for it, and no form stands there yet.
    pub waits: bool,
    /// Another document is there since then.
    pub changed: bool,
    pub began: Instant,
    pub step: Instant,
    pub done: Box<dyn FnOnce(Result<SignedIn, Stop>)>,
}

impl Trying {
    pub fn new(
        origin: String,
        name: &str,
        secret: Secret,
        by: Option<Uuid>,
        done: impl FnOnce(Result<SignedIn, Stop>) + 'static,
    ) -> Self {
        let now = Instant::now();
        let waits = by.is_some();
        Self {
            origin,
            name: name.into(),
            secret,
            turn: 0,
            sent: None,
            by,
            from: String::new(),
            waits,
            changed: false,
            began: now,
            step: now,
            done: Box::new(done),
        }
    }
}

/// What a page knows of signing in there.
#[derive(Default)]
pub struct Signing {
    /// 0 is no form, 1 asks only for the name, 2 for the password. 3 is out of sight with the password in it.
    pub form: Option<u8>,
    /// The window was told that passwords for programs are made here.
    pub makes: bool,
    /// Said on a page before the one that asks for the password.
    pub name: String,
    pub sent: Option<Sent>,
    /// The site took it, and the person did not say yet whether it is to be kept.
    pub offered: Option<Sent>,
    /// The cookies that were there while the form stood, each with a sign of its value.
    pub before: Vec<(String, u64)>,
    pub trying: Option<Trying>,
    signs: RandomState,
}

/// So long a session lasts for a person who closes Nova. The site ends it earlier when it wants to.
pub const LASTS: f64 = 30.0 * 86400.0;
const DAY: f64 = 86400.0;

impl Signing {
    pub fn cookies(&self, all: &Value) -> Vec<(String, u64)> {
        let sign = |c: &Value| self.signs.hash_one(c["value"].as_str().unwrap_or_default());
        list_of(all).map(|c| (name(c), sign(c))).collect()
    }

    /// The names of the cookies that came with the sign-in and are to last. Without them one is signed out.
    pub fn marks(&self, all: &Value, now: f64) -> Vec<String> {
        let had = self.cookies(all);
        let new = list_of(all).zip(&had).filter(|(_, it)| !self.before.contains(it)).map(|(c, _)| c);
        let lasts = |c: &&Value| c["session"] == true || c["expires"].as_f64().unwrap_or_default() > now + DAY;
        let new: Vec<_> = new.filter(lasts).collect();
        let deep = |c: &&&Value| c["httpOnly"] == true;
        let mut marks: Vec<_> = if new.iter().any(|c| deep(&c)) {
            new.iter().filter(deep).map(|c| name(c)).collect()
        } else {
            new.iter().map(|c| name(c)).collect()
        };
        marks.sort();
        marks.dedup();
        marks
    }
}

pub fn list_of(all: &Value) -> impl Iterator<Item = &Value> {
    all["cookies"].as_array().into_iter().flatten()
}

fn name(cookie: &Value) -> String {
    cookie["name"].as_str().unwrap_or_default().to_owned()
}

/// The cookies by which a site says itself that somebody is signed in there, whichever way they came in. It knows the
/// names of the large ones, and reads those that say it. Rather none than a wrong one: with that Nova would ask for nothing.
pub fn signed_in(all: &Value) -> Vec<String> {
    const KNOWN: [&str; 9] =
        ["li_at", "c_user", "sapisid", "sessionid", "sessionkey", "reddit_session", "sp_dc", "at-main", "login_info"];
    const SAYS: [&str; 7] =
        ["auth", "logged_in", "remember", "session-token", "session_token", "user_session", "access_token"];
    const NOT: [&str; 10] =
        ["csrf", "xsrf", "state", "nonce", "callback", "author", "oauth", "unauth", "verifier", "challenge"];
    let says = |c: &&Value| {
        let (name, value) = (name(c).to_lowercase(), c["value"].as_str().unwrap_or_default());
        let has = |words: &[&str]| words.iter().any(|it| name.contains(it));
        // Too short to be looked for inside of others: a lesson is no sign-in.
        let sso = name.split(|it: char| !it.is_alphanumeric()).any(|it| it == "sso");
        let there = !["", "0", "no", "false", "null", "deleted"].contains(&value);
        there && (KNOWN.contains(&&*name) || c["httpOnly"] == true && (sso || has(&SAYS)) && !has(&NOT))
    };
    list_of(all).filter(says).map(name).collect()
}

/// Where one page of the person's was since it stood quietly at a site: the names of the sites with a door to sign in, and
/// whether it came back from there with an answer. Which address that was is written nowhere.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Way {
    doors: Vec<String>,
    back: bool,
    last: Option<Instant>,
}

/// Who came back from a door does nothing new with it after so long.
const FORGOTTEN: Duration = Duration::from_mins(3);

impl Way {
    /// The page goes there, or is sent on there by a site.
    pub fn goes(&mut self, address: &str) {
        self.forgets();
        let Some(site) = site_of(address) else { return };
        if !self.doors.is_empty() && is_answer(address) {
            self.back = true;
        } else if is_door(address) {
            self.back = false;
            if !self.doors.contains(&site) && self.doors.len() < 8 {
                self.doors.push(site);
            }
        } else {
            return;
        }
        self.last = Some(Instant::now());
    }

    fn forgets(&mut self) {
        if self.last.is_some_and(|at| at.elapsed() > FORGOTTEN) {
            *self = Self::default();
        }
    }

    /// Nobody signs in on it.
    pub fn is_quiet(&mut self) -> bool {
        self.forgets();
        self.doors.is_empty()
    }

    /// What a window that this page opened did for it.
    pub fn joins(&mut self, other: &Self) {
        let new: Vec<_> = other.doors.iter().filter(|it| !self.doors.contains(it)).cloned().collect();
        self.doors.extend(new);
        self.back |= other.back;
        self.last = self.last.max(other.last);
    }
}

/// An address split as a site reads it: the first name of its host, the parts of its path, and the names behind the `?`.
fn split(address: &str) -> Option<(String, Vec<String>, Vec<String>)> {
    let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?.to_lowercase();
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut parts = path.split('/').map(String::from);
    let host = parts.next()?;
    let names = query.split('&').filter_map(|it| it.split('=').next()).filter(|it| !it.is_empty());
    Some((host.split('.').next().unwrap_or_default().into(), parts.collect(), names.map(String::from).collect()))
}

/// Where one signs in, for this site or for another one.
pub fn is_door(address: &str) -> bool {
    const HOSTS: [&str; 9] = ["login", "signin", "accounts", "auth", "sso", "idp", "oauth", "passport", "appleid"];
    const PARTS: [&str; 12] = [
        "login",
        "log-in",
        "signin",
        "sign-in",
        "sign_in",
        "sso",
        "saml",
        "saml2",
        "oauth",
        "oauth2",
        "authorize",
        "auth",
    ];
    const NAMES: [&str; 4] = ["client_id", "redirect_uri", "samlrequest", "openid.mode"];
    split(address).is_some_and(|(host, parts, names)| {
        HOSTS.contains(&&*host)
            || parts.iter().any(|it| PARTS.contains(&&**it))
            || names.iter().any(|it| NAMES.contains(&&**it))
    })
}

/// How a door sends one back: with something that the site asks it about.
fn is_answer(address: &str) -> bool {
    const PARTS: [&str; 4] = ["callback", "acs", "oauth-callback", "signin-oidc"];
    const NAMES: [&str; 7] =
        ["code", "ticket", "samlresponse", "id_token", "access_token", "oauth_token", "oauth_verifier"];
    split(address).is_some_and(|(_, parts, names)| {
        !names.iter().any(|it| it == "client_id")
            && (parts.iter().any(|it| PARTS.contains(&&**it)) || names.iter().any(|it| NAMES.contains(&&**it)))
    })
}

/// What a site keeps of anybody who only looks: against machines, for a consent, for a form, for a count.
fn is_visitors(name: &str) -> bool {
    const HAS: [&str; 30] = [
        "cf_",
        "cfruid",
        "cfuvid",
        "_abck",
        "ak_bmsc",
        "bm_s",
        "datadome",
        "incap",
        "visid",
        "nlbi",
        "reese84",
        "awsalb",
        "consent",
        "cookie",
        "gdpr",
        "optanon",
        "captcha",
        "csrf",
        "xsrf",
        "state",
        "nonce",
        "verifier",
        "challenge",
        "visitor",
        "guest",
        "anon",
        "device",
        "locale",
        "callback",
        "experiment",
    ];
    let name = name.to_lowercase();
    HAS.iter().any(|it| name.contains(it))
}

/// The cookies of sites as they were when a page of the person's stood quietly there: names, and a sign of what is in them.
/// In memory only.
#[derive(Default)]
pub struct Quiet {
    signs: RandomState,
    sites: VecDeque<(String, Vec<(String, u64)>)>,
}

impl Quiet {
    const MOST: usize = 200;

    fn list(&self, all: &Value) -> Vec<(String, u64)> {
        let sign = |c: &Value| self.signs.hash_one(c["value"].as_str().unwrap_or_default());
        list_of(all).map(|c| (name(c), sign(c))).collect()
    }

    pub fn stands(&mut self, address: &str, all: &Value) {
        let Some(site) = site_of(address) else { return };
        let its = self.list(all);
        self.sites.retain(|it| it.0 != site);
        self.sites.push_back((site, its));
        if self.sites.len() > Self::MOST {
            self.sites.pop_front();
        }
    }

    /// The names of what lasts and came to this site by a door elsewhere. Empty for who only looked at the door. Who came
    /// back with an answer has signed in, also where only what is in a cookie is new.
    pub fn came(&self, address: &str, all: &Value, way: &Way, now: f64) -> Vec<String> {
        let Some(site) = site_of(address) else { return vec![] };
        let before = self.sites.iter().find(|it| it.0 == site).map(|it| &it.1);
        let far = way.doors.iter().any(|it| *it != site);
        if !(way.back || far && before.is_some()) {
            return vec![];
        }
        let is_new = |it: &(String, u64)| match before {
            Some(all) if way.back => !all.contains(it),
            Some(all) => all.iter().all(|other| other.0 != it.0),
            None => true,
        };
        let deep = |c: &Value| {
            let there = !["", "0", "no", "false", "null", "deleted"].contains(&c["value"].as_str().unwrap_or_default());
            let lasts = c["session"] == true || c["expires"].as_f64().unwrap_or_default() > now + DAY;
            there && lasts && c["httpOnly"] == true && !is_visitors(&name(c))
        };
        let its = self.list(all);
        let mut marks: Vec<_> =
            list_of(all).zip(&its).filter(|(c, it)| deep(c) && is_new(it)).map(|(_, it)| it.0.clone()).collect();
        marks.sort();
        marks.dedup();
        marks
    }
}

pub fn has_marks(all: &Value, marks: &[String]) -> bool {
    marks.iter().all(|mark| list_of(all).any(|c| c["name"] == **mark))
}

/// Whether an agent hands the person a page so that they sign in there.
pub fn means_sign_in(words: &str) -> bool {
    let words = words.to_lowercase();
    let says = [
        "sign in",
        "sign-in",
        "signin",
        "signed in",
        "log in",
        "log-in",
        "login",
        "logged in",
        "password",
        "passkey",
        "two-factor",
        "code sent to",
    ];
    says.iter().any(|it| words.contains(it))
}

#[test]
fn only_words_of_signing_in_mean_it() {
    for words in ["Please sign in.", "The site wants your Password", "Type the code sent to your phone."] {
        assert!(means_sign_in(words), "{words}");
    }
    for words in ["Look at my account page and choose the plan.", "Solve the puzzle, please.", "Sign the form."] {
        assert!(!means_sign_in(words), "{words}");
    }
}

/// Those of the engine's that would go with it, each as it is but with days.
#[cfg_attr(not(windows), allow(dead_code, reason = "the engine of a Mac has them in its own words"))]
pub fn lasting(all: &Value, now: f64) -> Vec<Value> {
    let last = |c: &Value| {
        let mut new = c.clone();
        let it = new.as_object_mut()?;
        for gone in ["size", "session", "sameParty"] {
            it.remove(gone);
        }
        // Without a dot it belongs to this one host, and the engine takes that only from an address.
        let host = c["domain"].as_str()?;
        if !host.starts_with('.') {
            let safe = if c["secure"] == true || c["sourceScheme"] == "Secure" { "s" } else { "" };
            it.remove("domain");
            it.insert("url".into(), json!(format!("http{safe}://{host}/")));
        }
        it.insert("expires".into(), json!((now + LASTS).round()));
        Some(new)
    };
    // One of a place that has no name can only be written somewhere else.
    list_of(all).filter(|c| c["session"] == true && c["partitionKeyOpaque"] != true).filter_map(last).collect()
}

/// Where Google makes a password for a program. It opens the whole mailbox, so agents see and do nothing there, and what was
/// made leaves the page only by a press of the person in Nova's own window.
pub const MAKER: &str = "https://myaccount.google.com";
pub const MAKER_IS_THEIRS: &str = "Stopped here: this page makes passwords that open the person's whole mailbox, so only \
    they see it. If they want their mail in Nova, tell them: open the Inbox, press \"Connect a \
    mailbox\" and write the address. Nova then leads them here and takes the password over by one press. Never ask them for \
    that password.";

/// Whether passwords for programs are made at this address. With several accounts their number stands before the path. The
/// same rule as in `inside.js`.
pub fn makes(maker: &str, address: &str) -> bool {
    let Some(rest) = address.strip_prefix(maker).filter(|it| it.starts_with('/')) else { return false };
    let path = rest.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let own = path.strip_prefix("/u/").and_then(|it| it.split_once('/'));
    let own = own.filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    own.map_or(path, |(_, rest)| &path[path.len() - rest.len() - 1..]) == "/apppasswords"
}

/// Where the person's own app stands at Slack.
pub const APPS: &str = "https://api.slack.com";

/// Whether one app of theirs stands at this address: `/apps/A0123456789`, and what is below that.
pub fn is_app(at: &str, address: &str) -> bool {
    let Some(rest) = address.strip_prefix(at).and_then(|it| it.strip_prefix("/apps/A")) else { return false };
    let id = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Asks Nova's corner of the page itself. The page's own scripts are in another world and do not see it.
pub fn asks(what: &str) -> String {
    format!("(() => {{ if (typeof nova !== 'object') {{ {INSIDE} }} return {what} }})()")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[test]
    fn only_the_page_of_one_app_at_slack_has_its_number() {
        let is = |rest: &str| is_app(APPS, &format!("https://{rest}"));
        assert!(
            ["", "/", "/general?a=1", "/oauth", "#x"].iter().all(|it| is(&format!("api.slack.com/apps/A0123ABCD{it}")))
        );
        let others = [
            "api.slack.com/apps",
            "api.slack.com/apps?new_app=1",
            "api.slack.com/apps/A",
            "api.slack.com/apps/new",
            "api.slack.com/apps/A01.x",
            "api.slack.com.example.org/apps/A0123",
            "api.slack.com@example.org/apps/A0123",
            "example.org/https://api.slack.com/apps/A0123",
            "team.slack.com/apps/A0123",
        ];
        others.iter().for_each(|it| assert!(!is(it), "{it}"));
        assert!(!is_app(APPS, "http://api.slack.com/apps/A0123"));
    }

    #[test]
    fn only_the_makers_own_address_makes_passwords() {
        let is = |rest: &str| makes(MAKER, &format!("https://{rest}"));
        for good in ["", "/", "?pli=1&rapt=x", "#a"] {
            assert!(is(&format!("myaccount.google.com/apppasswords{good}")), "{good}");
        }
        assert!(is("myaccount.google.com/u/1/apppasswords"));
        for bad in [
            "myaccount.google.com",
            "myaccount.google.com/security",
            "myaccount.google.com/apppasswords/more",
            "myaccount.google.com/u/x/apppasswords",
            "myaccount.google.com/u//apppasswords",
            "myaccount.google.com/a?/apppasswords",
            "myaccount.google.com.example.org/apppasswords",
            "myaccount.google.com@example.org/apppasswords",
            "myaccount.google.com:444/apppasswords",
            "example.org/apppasswords",
            "example.org/https://myaccount.google.com/apppasswords",
        ] {
            assert!(!is(bad), "{bad}");
        }
        assert!(!makes(MAKER, "http://myaccount.google.com/apppasswords"));
    }

    #[derive(Default)]
    struct Tiny(Mutex<BTreeMap<String, Vec<u8>>>);

    impl Keys for Tiny {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            Ok(self.0.lock().unwrap().get(of).cloned().map(Zeroizing::new))
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().insert(of.into(), bytes.into());
            Ok(())
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.lock().unwrap().remove(of);
            Ok(())
        }
    }

    /// Hello opens it, and what lies open there is sealed.
    fn opens(all: &Logins, signed: &[u8], sites: &[String]) -> Result<Opened, String> {
        let opened = all.opens(signed, sites)?;
        all.seals(sites);
        Ok(opened)
    }

    /// One entry of it opens for nobody, as what an older Nova left in the keychain of a Mac.
    struct Shut(Tiny, &'static str);

    impl Keys for Shut {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            if of == self.1 { Err("An older Nova keeps this.".into()) } else { self.0.read(of) }
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.write(of, bytes)
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn a_site_has_one_entry_however_many_sign_in() {
        let tiny = Arc::new(Tiny::default());
        let all = Logins::new(tiny.clone());
        let site = "https://a.example";
        let new = |words: &str| Secret::new(words.into());
        all.keep(site, "ada", new("one")).unwrap();
        all.keep(site, "bob", new("two")).unwrap();
        all.keep(site, "ada", new("three")).unwrap();
        assert_eq!(all.names(site).unwrap(), ["ada", "bob"]);
        assert_eq!(all.secret(site, "ada").unwrap(), Some(new("three")));
        assert_eq!(all.secret("http://a.example", "ada").unwrap(), None, "another scheme is another site");
        assert_eq!(tiny.0.lock().unwrap().len(), 1);
        all.forget(site, "ada").unwrap();
        all.forget(site, "bob").unwrap();
        assert!(tiny.0.lock().unwrap().is_empty(), "nothing stays of a site without anybody");
        assert_eq!(format!("{:?}", new("three")), "(hidden)");
    }

    /// Another browser kept it when the site had no lock. Its page has one now, and that is where one signs in.
    #[test]
    fn what_was_kept_before_a_site_had_a_lock_is_offered_behind_it_and_never_the_other_way() {
        let all = Logins::new(Arc::new(Tiny::default()));
        let new = |words: &str| Secret::new(words.into());
        let (old, now) = ("http://a.example", "https://a.example");
        all.keep(old, "ada", new("one")).unwrap();
        all.keep(old, "bob", new("two")).unwrap();
        assert_eq!(all.offered(now).unwrap(), ["bob", "ada"]);
        assert_eq!(all.secret(now, "ada").unwrap(), Some(new("one")));
        // One that is kept there too comes first, and with the password that counts there.
        all.keep(now, "ada", new("three")).unwrap();
        assert_eq!(all.offered(now).unwrap(), ["ada", "bob"]);
        assert_eq!(all.secret(now, "ada").unwrap(), Some(new("three")));
        assert_eq!(all.secret(old, "ada").unwrap(), Some(new("one")));
        // Nothing of a page with a lock goes into one without, and nothing to another port or another name.
        all.keep("https://b.example", "eve", new("four")).unwrap();
        assert!(all.offered("http://b.example").unwrap().is_empty());
        assert_eq!(all.secret("http://b.example", "eve").unwrap(), None);
        for other in ["https://a.example:8443", "https://www.a.example", "https://a.example.org", "https://a", ""] {
            assert!(all.offered(other).unwrap().is_empty(), "{other}");
            assert_eq!(all.secret(other, "ada").unwrap(), None, "{other}");
        }
    }

    #[test]
    fn what_was_kept_before_a_site_had_a_lock_opens_there_also_when_it_is_sealed() {
        let all = Logins::new(Arc::new(Tiny::default()));
        let (old, now) = ("http://a.example", "https://a.example");
        all.keep(old, "ada", Secret::new("one".into())).unwrap();
        assert_eq!(opens(&all, b"what Hello signed", &[old.into()]), Ok(Opened::Fine));
        assert_eq!(all.secret(now, "ada").unwrap(), Some(Secret::new("one".into())));
    }

    /// It can add somebody, and never take away what is kept behind the lock.
    #[test]
    fn what_was_kept_before_a_site_had_a_lock_and_opens_for_nobody_takes_nothing_away() {
        let new = |words: &str| Secret::new(words.into());
        let (old, now) = ("http://a.example", "https://a.example");
        let all = Logins::new(Arc::new(Shut(Tiny::default(), old)));
        all.keep(now, "ada", new("one")).unwrap();
        assert_eq!(all.offered(now), Ok(vec!["ada".to_owned()]));
        assert_eq!(all.secret(now, "ada"), Ok(Some(new("one"))));
        for (name, secret, offered) in [("ada", "one", None), ("ada", "two", Some(true)), ("bob", "two", Some(false))] {
            assert_eq!(all.can_keep(now, name, &new(secret)), offered, "{name} {secret}");
        }
    }

    #[test]
    fn a_sign_in_is_offered_unless_it_is_kept_already_also_from_before_the_site_had_a_lock() {
        let new = |words: &str| Secret::new(words.into());
        let (old, now) = ("http://a.example", "https://a.example");
        let tiny = Arc::new(Tiny::default());
        let all = Logins::new(tiny.clone());
        all.keep(old, "ada", new("one")).unwrap();
        for (name, secret, offered) in [("ada", "one", None), ("ada", "two", Some(true)), ("bob", "two", Some(false))] {
            assert_eq!(all.can_keep(now, name, &new(secret)), offered, "{name} {secret}");
        }
        // Hello sealed it, and was not asked since Nova began.
        assert_eq!(opens(&all, b"what Hello signed", &[old.into()]), Ok(Opened::Fine));
        let all = Logins::new(tiny);
        assert_eq!(
            all.can_keep(old, "ada", &new("two")),
            None,
            "it is kept there, and nobody can say whether it is another"
        );
        assert_eq!(all.can_keep(now, "ada", &new("two")), Some(false), "nothing is kept here");
    }

    /// Names as these sites give them, to who is signed in and to who only looks.
    #[test]
    fn what_an_agent_has_without_an_answer_ends_and_never_counts_more_than_one() {
        let (by, page) = (Uuid::from_u128(1), "https://x.example/home");
        let mut sites = Sites::default();
        let is = |sites: &Sites| (sites.open(page, Some(by)), sites.unsaid(page, Some(by)));
        sites.are(vec![("x.example".into(), Agents::Ask)]);
        assert_eq!(is(&sites), (false, true));
        for said in [None, Some(true), Some(false)] {
            said.into_iter().for_each(|yes| sites.says(by, "x.example", yes));
            sites.freely = vec![(by, "x.example".into())];
            assert_eq!(is(&sites), (said != Some(false), false), "{said:?}");
            sites.freely.clear();
            assert_eq!(is(&sites), (said == Some(true), said.is_none()), "{said:?}: as if it had never been");
        }
        sites.freely = vec![(by, "y.example".into())];
        sites.are(vec![("y.example".into(), Agents::Never)]);
        assert!(!sites.open("https://y.example/", Some(by)), "closed to all agents is closed");
    }

    #[test]
    fn a_site_tells_a_visitor_from_somebody_signed_in() {
        let said = |all: &[(&str, &str, bool)]| {
            let one =
                |(name, value, deep): &(&str, &str, bool)| json!({ "name": name, "value": value, "httpOnly": deep });
            signed_in(&json!({ "cookies": all.iter().map(one).collect::<Vec<_>>() })).join(" ")
        };
        for (site, visitor, inside, marks) in [
            (
                "x",
                vec![("guest_id", "v1", false), ("gt", "1", false), ("ct0", "a", false)],
                vec![("auth_token", "8c", true), ("twid", "u", false)],
                "auth_token",
            ),
            (
                "github",
                vec![("_gh_sess", "a", true), ("logged_in", "no", true)],
                vec![("logged_in", "yes", true), ("user_session", "b", true)],
                "logged_in user_session",
            ),
            (
                "google",
                vec![("NID", "5", true), ("__Secure-ENID", "2", true)],
                vec![("SAPISID", "a", false), ("SID", "g", false)],
                "SAPISID",
            ),
            (
                "linkedin",
                vec![("bcookie", "v", false), ("JSESSIONID", "ajax", false), ("li_gc", "M", false)],
                vec![("li_at", "AQ", true)],
                "li_at",
            ),
            (
                "an app",
                vec![
                    ("__Host-next-auth.csrf-token", "a", true),
                    ("__Secure-next-auth.callback-url", "b", true),
                    ("oauth_state", "c", true),
                ],
                vec![("__Secure-next-auth.session-token", "e", true)],
                "__Secure-next-auth.session-token",
            ),
            (
                "a blog",
                vec![("wordpress_test_cookie", "a", true), ("comment_author_1", "me", true), ("PHPSESSID", "a", true)],
                vec![("wordpress_logged_in_1", "ada", true)],
                "wordpress_logged_in_1",
            ),
            (
                "a small one",
                vec![("sessionid", "", true), ("remember_token", "deleted", true)],
                vec![("remember_token", "1a", true)],
                "remember_token",
            ),
        ] {
            assert_eq!((&*said(&visitor), &*said(&[visitor.clone(), inside].concat())), ("", marks), "{site}");
        }
    }

    fn holds(tiny: &Tiny, words: &str) -> bool {
        tiny.0.lock().unwrap().values().any(|it| it.windows(words.len()).any(|part| part == words.as_bytes()))
    }

    #[test]
    fn a_short_word_of_signing_in_counts_only_by_itself() {
        let says = |name: &str| {
            let one = json!({ "name": name, "value": "8c1", "httpOnly": true, "domain": "a.example" });
            !signed_in(&json!({ "cookies": [one] })).is_empty()
        };
        for name in ["sso", "sso-rw", "__sso", "x_sso_token", "SSO.id"] {
            assert!(says(name), "{name}");
        }
        for name in ["lesson_id", "accessories_seen", "processor", "ssoftware"] {
            assert!(!says(name), "{name}");
        }
    }

    /// A new cookie alone says nothing: a site gives those to everybody. It counts for who was at a door elsewhere.
    #[test]
    fn who_came_by_a_door_elsewhere_is_signed_in_and_a_visitor_is_not() {
        let site = "https://shop.example/home";
        let cookies = |all: &[(&str, &str, bool)]| {
            let one = |(name, value, deep): &(&str, &str, bool)| json!({ "name": name, "value": value, "httpOnly": deep, "session": false, "expires": 9e9 });
            json!({ "cookies": all.iter().map(one).collect::<Vec<_>>() })
        };
        let visitor = [("room", "1", true), ("lang", "en", false), ("__cf_bm", "a", true)];
        let after = [
            ("room", "2", true),
            ("lang", "de", false),
            ("__cf_bm", "b", true),
            ("cf_clearance", "c", true),
            ("cookie_consent", "all", true),
        ];
        let inside = [&after[..], &[("wl", "8c", true)]].concat();
        let mut quiet = Quiet::default();
        quiet.stands(site, &cookies(&visitor));
        let way = |all: &[&str]| {
            let mut way = Way::default();
            all.iter().for_each(|it| way.goes(it));
            way
        };
        let came = |way: &Way, all: &[(&str, &str, bool)]| quiet.came(site, &cookies(all), way, 0.0).join(" ");
        let door = "https://accounts.other.example/sign-in?redirect=shop";
        // They looked at the door and went back, or never were there.
        assert_eq!(came(&way(&[door, site]), &after), "");
        assert_eq!(came(&way(&["https://news.example/today", site]), &inside), "");
        assert_eq!(
            came(&way(&["https://shop.example/login", site]), &inside),
            "",
            "its own door has a form that says it"
        );
        // They came in, with an answer in the address or without one.
        assert_eq!(came(&way(&[door, site]), &inside), "wl");
        let answer = "https://shop.example/auth/callback?code=1&state=2";
        assert_eq!(came(&way(&[door, answer, site]), &inside), "room wl", "it also gave a new number to who was there");
        // Nova never saw the site before.
        let new = Quiet::default();
        assert_eq!(new.came(site, &cookies(&inside), &way(&[door, site]), 0.0), Vec::<String>::new());
        assert_eq!(new.came(site, &cookies(&inside), &way(&[door, answer, site]), 0.0), ["room", "wl"]);
        for (it, is) in [
            ("https://accounts.google.com/v3/signin/identifier", true),
            ("https://id.example/oauth/authorize?client_id=a&redirect_uri=b", true),
            ("https://shop.example/author/login-tips", false),
            ("https://shop.example/?q=sign-in", false),
            ("about:blank", false),
        ] {
            assert_eq!(is_door(it), is, "{it}");
        }
        assert!(!format!("{:?}", way(&[door, answer])).contains("code"), "no address is kept");
    }

    /// Who reads the store finds names, and no password.
    #[test]
    fn what_is_kept_is_sealed_and_opens_for_the_same_hello() {
        let tiny = Arc::new(Tiny::default());
        let (site, new) = ("https://a.example", |words: &str| Secret::new(words.into()));
        let all = Logins::new(tiny.clone());
        all.keep(site, "ada", new("tiger-1")).unwrap();
        assert!(holds(&tiny, "tiger-1") && !all.can_seal(), "without Hello it is as it was");
        // What was there before is sealed with it.
        assert_eq!(opens(&all, b"signed by one", &[site.into(), "https://b.example".into()]), Ok(Opened::Fine));
        assert!(!holds(&tiny, "tiger-1") && holds(&tiny, "ada") && all.is_open());
        assert_eq!(all.secret(site, "ada"), Ok(Some(new("tiger-1"))));

        // Nova begins again. What is new is sealed without asking, and nothing opens before.
        let all = Logins::new(tiny.clone());
        assert!(all.can_seal() && !all.is_open());
        all.keep(site, "bob", new("lion-2")).unwrap();
        assert!(!holds(&tiny, "lion-2"));
        assert_eq!(all.names(site).unwrap(), ["bob", "ada"]);
        assert_eq!([all.secret(site, "ada"), all.secret(site, "bob")], [Err(LOCKED.into()), Err(LOCKED.into())]);
        assert_eq!(opens(&all, b"signed by one", &[site.into()]), Ok(Opened::Fine));
        assert_eq!(
            [all.secret(site, "ada"), all.secret(site, "bob")],
            [Ok(Some(new("tiger-1"))), Ok(Some(new("lion-2")))]
        );
        // One entry cannot be laid into the place of another.
        let there = tiny.0.lock().unwrap()[site].clone();
        tiny.0.lock().unwrap().insert("https://evil.example".into(), there);
        assert_eq!(all.secret("https://evil.example", "ada"), Err(OTHER.into()));
    }

    /// The person showed that it is them. One entry that the key store does not give is no reason to open nothing.
    #[test]
    fn a_site_that_cannot_be_read_keeps_no_other_from_opening() {
        let (shut, site) = ("https://a.example", "https://b.example");
        let keys = Arc::new(Shut(Tiny::default(), shut));
        let all = Logins::new(keys.clone());
        all.keep(site, "ada", Secret::new("tiger-1".into())).unwrap();
        assert_eq!(opens(&all, b"signed by one", &[shut.into(), site.into()]), Ok(Opened::Fine));
        assert!(!holds(&keys.0, "tiger-1"), "what stands behind it in the row is sealed too");
        assert_eq!(all.secret(site, "ada"), Ok(Some(Secret::new("tiger-1".into()))));
        assert!(all.names(shut).is_err(), "and nobody calls it empty");
    }

    /// Nova ends in the middle: this many calls are still heard. `took`: the last one was, and nobody heard back.
    struct Ends(Arc<Tiny>, AtomicUsize, bool);

    impl Ends {
        fn hears<T>(&self, does: impl Fn() -> Result<T, String>) -> Result<T, String> {
            let left = self.1.load(Ordering::SeqCst);
            self.1.store(left.saturating_sub(1), Ordering::SeqCst);
            if left > 1 || left == 1 && !self.2 {
                return does();
            }
            if left == 1 {
                _ = does();
            }
            Err("Nova is gone.".into())
        }
    }

    impl Keys for Ends {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.hears(|| self.0.read(of))
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            self.hears(|| self.0.write(of, bytes))
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.hears(|| self.0.remove(of))
        }
    }

    const THREE: [(&str, &str, &str); 3] = [
        ("https://a.example", "ada", "tiger-1"),
        ("https://a.example", "bob", "lion-2"),
        ("https://b.example", "ada", "bear-3"),
    ];

    fn sites() -> [String; 2] {
        ["https://a.example".to_owned(), "https://b.example".to_owned()]
    }

    /// As a Nova from before there was a vault left it, with what Hello signed as the key itself.
    fn older(tiny: &Tiny, signed: &[u8]) {
        let lock = Key::of(signed).lock();
        tiny.write(LOCK, lock.bytes()).unwrap();
        for site in sites() {
            let its = THREE.iter().rev().filter(|it| it.0 == site);
            let its: Vec<_> = its
                .map(|(site, name, words)| {
                    (name, json!({ "sealed": BASE64.encode(lock.seal(words.as_bytes(), &place(site, name)).unwrap()) }))
                })
                .collect();
            tiny.write(&site, &serde_json::to_vec(&its).unwrap()).unwrap();
        }
    }

    /// What is there and opens goes only when the new one is there and opens. So it is for what lay open, for what an older
    /// Nova sealed, and for what was sealed before Hello was set up anew and came back with the code.
    #[test]
    fn nothing_that_is_kept_is_lost_wherever_the_sealing_ends() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum From {
            Open,
            Older,
            Code,
        }
        let sites = sites();
        for from in [From::Open, From::Older, From::Code] {
            let mut beside = false;
            for (calls, took) in (0..80).flat_map(|n| [(n, false), (n, true)]) {
                let (tiny, mut code) = (Arc::new(Tiny::default()), Secret::new(String::new()));
                match from {
                    From::Older => older(&tiny, b"signed by one"),
                    _ => {
                        let open = Logins::new(tiny.clone());
                        THREE.iter().for_each(|it| open.keep(it.0, it.1, Secret::new(it.2.into())).unwrap());
                        if from == From::Code {
                            opens(&open, b"signed before", &sites).unwrap();
                            code = open.new_code().unwrap();
                        }
                    }
                }
                let does = |keys: Arc<dyn Keys>| {
                    let it = Logins::new(keys);
                    it.opens(b"signed by one", &sites)?;
                    if from == From::Code {
                        it.recovers(code.words())?;
                    }
                    it.seals(&sites);
                    Ok::<_, String>(it)
                };
                _ = does(Arc::new(Ends(tiny.clone(), AtomicUsize::new(calls), took)));
                let at = format!("{from:?}, after {calls} calls, {took}");
                for site in &sites {
                    // What each published Nova since 0.0.3 makes of it: words that it fills in, or sealed ones that it asks
                    // Hello for.
                    let lines: Vec<(String, Value)> =
                        serde_json::from_slice(&tiny.read(site).unwrap().unwrap()).unwrap();
                    assert!(lines.iter().all(|it| it.1.is_string() || it.1["sealed"].is_string()), "{at}");
                    beside |= lines.iter().any(|it| it.1["open"].is_string() || it.1["new"].is_string());
                }
                let next = does(tiny.clone()).unwrap();
                assert_eq!(next.names(&sites[0]).unwrap(), ["bob", "ada"], "{at}");
                for (site, name, words) in THREE {
                    assert_eq!(next.secret(site, name), Ok(Some(Secret::new(words.into()))), "{at}");
                    assert!(!holds(&tiny, words), "{at}: the next time goes on with it");
                }
                assert_eq!(next.seals(&sites), Counts { open: 0, locked: 3, stuck: 0 }, "{at}");
                // It is sealed for the vault, and Hello opens that. Nothing from before is needed any more.
                tiny.remove(LOCK).unwrap();
                let next = Logins::new(tiny.clone());
                assert_eq!(next.opens(b"signed by one", &sites), Ok(Opened::Fine), "{at}");
                assert_eq!(next.secret(THREE[0].0, "ada"), Ok(Some(Secret::new("tiger-1".into()))), "{at}");
            }
            assert!(beside, "{from:?}: both lie there until the new one was read back");
        }
    }

    /// Takes nothing and gives nothing away.
    struct Firm(Tiny, AtomicBool);
    impl Keys for Firm {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            if self.1.load(Ordering::SeqCst) { Err("It is locked.".into()) } else { self.0.write(of, bytes) }
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            if self.1.load(Ordering::SeqCst) { Err("It is locked.".into()) } else { self.0.remove(of) }
        }
    }

    #[test]
    fn why_the_store_does_not_do_it_is_what_the_person_reads() {
        let keys = Arc::new(Firm(Tiny::default(), AtomicBool::new(false)));
        let all = Logins::new(keys.clone());
        let (site, words) = ("https://a.example", || Secret::new("tiger-1".into()));
        all.keep(site, "ada", words()).unwrap();
        keys.1.store(true, Ordering::SeqCst);
        let no = || Err("It is locked.".to_owned());
        assert_eq!((all.forget(site, "ada"), all.keep(site, "bob", words())), (no(), no()));
        let new = Login { origin: site.into(), name: "bob".into(), secret: words() };
        assert_eq!(all.keep_all(vec![new], false).map(drop), no());
        assert_eq!(all.names(site).unwrap(), ["ada"]);
    }

    /// Writes down something else than it was given, and says that all is well.
    struct Wrong(Tiny);

    impl Keys for Wrong {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            let words = String::from_utf8_lossy(bytes).replace("\"sealed\":\"", "\"sealed\":\"AAAA");
            self.0.write(of, if of == VAULT { bytes } else { words.as_bytes() })
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn the_open_one_stays_when_what_was_read_back_does_not_open() {
        let (keys, site) = (Arc::new(Wrong(Tiny::default())), "https://a.example");
        let all = Logins::new(keys);
        all.keep(site, "ada", Secret::new("tiger-1".into())).unwrap();
        opens(&all, b"signed by one", &[site.into()]).unwrap();
        assert_eq!(all.secret(site, "ada"), Ok(Some(Secret::new("tiger-1".into()))));
    }

    /// As in Windows, where an entry takes only so much, and a sealed one is longer.
    struct Tight(Arc<dyn Keys>);

    impl Keys for Tight {
        fn room(&self) -> usize {
            600
        }
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            if bytes.len() > self.room() { Err(NO_ROOM.into()) } else { self.0.write(of, bytes) }
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn a_site_with_many_has_room_for_all_of_them_sealed() {
        let (tiny, site) = (Arc::new(Tiny::default()), "https://a.example");
        let (all, sites) = (Logins::new(Arc::new(Tight(tiny.clone()))), [site.to_owned()]);
        let (name, words) = (|n: usize| format!("ada{n}"), |n: usize| format!("tiger-{n}-"));
        (0..20).for_each(|n| all.keep(site, &name(n), Secret::new(words(n))).unwrap());
        assert_eq!(opens(&all, b"signed by one", &sites), Ok(Opened::Fine));
        assert_eq!(all.seals(&sites), Counts { open: 0, locked: 20, stuck: 0 });
        let newest_first: Vec<_> = (0..20).rev().map(name).collect();
        assert_eq!(all.names(site).unwrap(), newest_first);
        for n in 0..20 {
            assert_eq!(all.secret(site, &name(n)), Ok(Some(Secret::new(words(n)))));
            assert!(!holds(&tiny, &words(n)));
        }
        // Another password for one that stands far behind, and one more.
        all.keep(site, &name(3), Secret::new("lion-3".into())).unwrap();
        all.keep(site, "bob", Secret::new("lion-4".into())).unwrap();
        assert_eq!(all.names(site).unwrap()[..3], ["bob", "ada3", "ada19"]);
        assert_eq!(all.names(site).unwrap().len(), 21);
        assert_eq!(all.secret(site, "ada3"), Ok(Some(Secret::new("lion-3".into()))));
        // What goes leaves nothing behind, in whichever entry it stood.
        for (n, name) in all.names(site).unwrap().into_iter().enumerate() {
            all.forget(site, &name).unwrap();
            assert_eq!(all.names(site).unwrap().len(), 20 - n);
        }
        assert_eq!(tiny.0.lock().unwrap().keys().collect::<Vec<_>>(), [VAULT]);
        // From another browser, and one that is too long for any entry.
        let new = |n: usize| Login { origin: site.into(), name: name(n), secret: Secret::new(words(n)) };
        let long = Login { origin: site.into(), name: "eve".into(), secret: Secret::new("x".repeat(900)) };
        let came = all.keep_all([long].into_iter().chain((0..9).map(new)).collect(), false).unwrap();
        assert_eq!((came.new.len(), came.lost, all.names(site).unwrap().len()), (9, 1, 9));
    }

    /// Whatever moves from one entry of a site into the next is in one of them at every moment.
    #[test]
    fn nobody_is_lost_between_two_entries_of_a_site() {
        let (site, name) = ("https://a.example", |n: usize| format!("ada{n}"));
        let words = |n: usize| format!("tiger-{n}-");
        for (calls, took) in (0..70).flat_map(|n| [(n, false), (n, true)]) {
            let tiny = Arc::new(Tiny::default());
            let all = Logins::new(Arc::new(Tight(tiny.clone())));
            (0..9).for_each(|n| all.keep(site, &name(n), Secret::new(words(n))).unwrap());
            let ends = Logins::new(Arc::new(Tight(Arc::new(Ends(tiny.clone(), AtomicUsize::new(calls), took)))));
            let said = || -> Result<(), String> {
                ends.opens(b"signed by one", &[site.into()])?;
                ends.seals(&[site.into()]);
                ends.keep(site, "ada2", Secret::new("lion-2".into()))?;
                ends.forget(site, "ada8")?;
                ends.forget(site, "ada7")
            };
            _ = said();
            let at = format!("after {calls} calls, {took}");
            let next = Logins::new(Arc::new(Tight(tiny.clone())));
            opens(&next, b"signed by one", &[site.into()]).unwrap();
            for n in 0..7 {
                let is = next.secret(site, &name(n)).unwrap();
                let is = is.unwrap_or_else(|| panic!("{at}: {n} is gone"));
                assert!(is.words() == words(n) || n == 2 && is.words() == "lion-2", "{at}: {n}");
                assert!(!holds(&tiny, &words(n)), "{at}: one of {n} lies open");
            }
        }
    }

    /// Another Nova keeps one while all is being sealed.
    struct Meanwhile(Arc<Tiny>, AtomicUsize);

    impl Keys for Meanwhile {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            if of == "https://a0.example" && self.1.fetch_add(1, Ordering::SeqCst) == 0 {
                let new = json!([["new", "lion-1"], ["ada", "tiger-1"]]);
                self.0.write("https://a39.example", new.to_string().as_bytes())?;
            }
            self.0.write(of, bytes)
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn what_another_nova_keeps_meanwhile_stays() {
        let tiny = Arc::new(Tiny::default());
        let sites: Vec<_> = (0..40).map(|n| format!("https://a{n}.example")).collect();
        let open = Logins::new(tiny.clone());
        sites.iter().for_each(|it| open.keep(it, "ada", Secret::new("tiger-1".into())).unwrap());
        let all = Logins::new(Arc::new(Meanwhile(tiny.clone(), AtomicUsize::new(0))));
        opens(&all, b"signed by one", &sites).unwrap();
        assert_eq!(all.names(&sites[39]).unwrap(), ["new", "ada"]);
        assert!(!holds(&tiny, "lion-1") && !holds(&tiny, "tiger-1"));
    }

    /// Hello was set up anew, and what the old one signed comes never again.
    #[test]
    fn a_recovery_code_brings_all_of_it_back() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        let new = |words: &str| Secret::new(words.into());
        let all = Logins::new(tiny.clone());
        assert_eq!(all.code(), Code::NoVault);
        THREE.iter().for_each(|it| all.keep(it.0, it.1, new(it.2)).unwrap());
        opens(&all, b"signed by one", &sites).unwrap();
        assert_eq!((all.code(), all.waits_for_code()), (Code::Missing, false));
        let first = all.new_code().unwrap();
        assert_eq!(all.code(), Code::Missing, "the person did not take it yet");
        let code = all.new_code().unwrap();
        all.code_is_saved(code.words()).unwrap();
        assert_eq!(all.code(), Code::Saved);
        assert!(!holds(&tiny, code.words()) && !holds(&tiny, &code.words().replace('-', "")));

        closes();
        let all = Logins::new(tiny.clone());
        assert_eq!(opens(&all, b"signed by two", &sites), Ok(Opened::Reset));
        assert_eq!(all.seals(&sites), Counts { open: 0, locked: 3, stuck: 3 });
        assert!(all.waits_for_code());
        assert_eq!(all.secret(THREE[0].0, "ada"), Err(OTHER.into()));
        all.keep(THREE[0].0, "eve", new("fox-4")).unwrap();
        assert_eq!(all.recovers(first.words()), Ok(false), "only the last one counts");
        assert!(all.recovers("AAAAA").is_err());
        assert_eq!(all.recovers(code.words()), Ok(true));
        assert_eq!(all.seals(&sites), Counts { open: 0, locked: 4, stuck: 0 });
        // The code alone opens it where no Hello is, and one that is set up after that opens the same vault.
        let it = Logins::new(tiny.clone());
        it.locks(Some(false));
        assert_eq!((it.recovers(code.words()), it.secret(THREE[0].0, "ada")), (Ok(true), Ok(Some(new("tiger-1")))));
        assert_eq!(it.opens(b"signed by three", &sites), Ok(Opened::Fine));
        assert_eq!(it.seals(&sites), Counts { open: 0, locked: 4, stuck: 0 });
        assert_eq!(Logins::new(tiny.clone()).opens(b"signed by three", &sites), Ok(Opened::Fine));
        // From now on the new Hello opens all of it, and so does the code that the person has.
        let opened = [
            |it: &Logins, _: &Secret| it.opens(b"signed by three", &[]).map(|it| it == Opened::Fine),
            |it: &Logins, code: &Secret| it.recovers(code.words()),
        ];
        for opens in opened {
            let it = Logins::new(tiny.clone());
            assert_eq!((opens(&it, &code), it.code()), (Ok(true), Code::Saved));
            for (site, name, words) in THREE.into_iter().chain([(THREE[0].0, "eve", "fox-4")]) {
                assert_eq!(it.secret(site, name), Ok(Some(new(words))));
            }
        }
    }

    #[test]
    fn who_has_no_code_can_give_up_what_nothing_opens() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        older(&tiny, b"signed by one");
        let all = Logins::new(tiny.clone());
        assert_eq!(opens(&all, b"signed by two", &sites), Ok(Opened::Reset));
        assert!(!all.waits_for_code(), "nobody ever had one");
        all.keep(THREE[0].0, "eve", Secret::new("fox-4".into())).unwrap();
        assert_eq!(all.gives_up(&sites, true), Ok(3));
        assert_eq!((all.names(&sites[0]), all.names(&sites[1])), (Ok(vec!["eve".into()]), Ok(vec![])));
        assert_eq!(all.secret(THREE[0].0, "eve"), Ok(Some(Secret::new("fox-4".into()))));
        // And where there is no Hello at all any more.
        all.keep(THREE[2].0, "ada", Secret::new("fox-5".into())).unwrap();
        closes();
        let all = Logins::new(tiny.clone());
        all.locks(Some(false));
        all.keep(THREE[2].0, "bob", Secret::new("fox-6".into())).unwrap();
        assert_eq!(all.gives_up(&sites, false), Ok(2));
        assert_eq!(all.secret(THREE[2].0, "bob"), Ok(Some(Secret::new("fox-6".into()))));
        assert_eq!(tiny.0.lock().unwrap().len(), 1);
    }

    /// A file is older than what the person saved last, and the code can still bring that.
    #[test]
    fn what_a_code_may_still_open_is_not_replaced_by_a_file() {
        for reset in [true, false] {
            let (tiny, sites) = (Arc::new(Tiny::default()), sites());
            let new = |words: &str| Secret::new(words.into());
            let all = Logins::new(tiny.clone());
            THREE.iter().for_each(|it| all.keep(it.0, it.1, new(it.2)).unwrap());
            opens(&all, b"signed by one", &sites).unwrap();
            let code = all.new_code().unwrap();
            all.code_is_saved(code.words()).unwrap();
            closes();
            let all = apart(tiny.clone());
            if reset {
                assert_eq!(opens(&all, b"signed by two", &sites), Ok(Opened::Reset));
            } else {
                all.locks(Some(false));
            }
            let one = |name: &str| Login { origin: THREE[0].0.into(), name: name.into(), secret: new("an-older-one") };
            let came = all.keep_all(vec![one("ada"), one("new")], false).unwrap();
            assert_eq!(came.new, [(THREE[0].0.to_owned(), "new".to_owned())]);
            assert_eq!(all.recovers(code.words()), Ok(true));
            assert_eq!(all.secret(THREE[0].0, "ada"), Ok(Some(new("tiger-1"))), "{reset}");
        }
    }

    /// Nobody could open it again.
    #[test]
    fn nothing_new_is_sealed_for_a_lock_whose_key_is_gone() {
        let (tiny, site) = (Arc::new(Tiny::default()), "https://a.example");
        let new = |words: &str| Secret::new(words.into());
        opens(&Logins::new(tiny.clone()), b"signed by one", &[]).unwrap();
        let all = Logins::new(tiny.clone());
        assert!(all.can_seal());
        all.locks(Some(false));
        assert!(!all.can_seal());
        all.keep(site, "ada", new("tiger-1")).unwrap();
        let bob = Login { origin: site.into(), name: "bob".into(), secret: new("lion-2") };
        assert_eq!(all.keep_all(vec![bob], false).unwrap().lost, 0);
        for (name, words) in [("ada", "tiger-1"), ("bob", "lion-2")] {
            assert_eq!(all.secret(site, name), Ok(Some(new(words))));
        }
        assert_eq!(all.seals(&[site.into()]), Counts { open: 2, locked: 0, stuck: 0 });
        // With the next Hello it is sealed as before.
        assert_eq!(opens(&all, b"signed by two", &[site.into()]), Ok(Opened::Reset));
        assert!(all.can_seal() && !holds(&tiny, "tiger-1"));
    }

    /// As another Nova of this computer has it: nothing of it lies in the memory of this one.
    fn apart(keys: Arc<dyn Keys>) -> Logins {
        Logins(Arc::new(Both {
            keys,
            ring: Arc::default(),
            key: Default::default(),
            deaf: Default::default(),
            lately: Mutex::default(),
            no_code: AtomicBool::new(false),
        }))
    }

    /// The person resets Hello in the settings of the system while one window has all of it open. Another one asks the new one.
    #[test]
    fn a_hello_that_is_set_up_anew_while_a_window_is_open_opens_the_same() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        let new = |words: &str| Secret::new(words.into());
        let (a, b) = (Logins::new(tiny.clone()), Logins::new(tiny.clone()));
        THREE.iter().for_each(|it| a.keep(it.0, it.1, new(it.2)).unwrap());
        opens(&a, b"signed by one", &sites).unwrap();
        assert_eq!(opens(&b, b"signed by two", &sites), Ok(Opened::Fine));
        a.keep(THREE[0].0, "eve", new("fox-4")).unwrap();
        for all in [&b, &Logins::new(tiny.clone())] {
            assert_eq!(opens(all, b"signed by two", &sites), Ok(Opened::Fine));
            for (site, name, words) in THREE.into_iter().chain([(THREE[0].0, "eve", "fox-4")]) {
                assert_eq!(all.secret(site, name), Ok(Some(new(words))));
            }
            assert_eq!(all.seals(&sites), Counts { open: 0, locked: 4, stuck: 0 });
        }
    }

    /// Another Nova of this computer began a vault of its own meanwhile. That one counts, and this one takes nothing away of
    /// which it cannot say whether it opens.
    #[test]
    fn who_has_the_vault_before_open_goes_by_the_newest_one() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        let new = |words: &str| Secret::new(words.into());
        let (a, b) = (apart(tiny.clone()), Logins::new(tiny.clone()));
        a.keep(THREE[0].0, "ada", new("tiger-1")).unwrap();
        opens(&a, b"signed by one", &sites).unwrap();
        assert_eq!(opens(&b, b"signed by two", &sites), Ok(Opened::Reset));
        b.keep(THREE[2].0, "ada", new("bear-3")).unwrap();
        a.keep(THREE[0].0, "bob", new("lion-2")).unwrap();
        assert_eq!(b.secret(THREE[0].0, "bob"), Ok(Some(new("lion-2"))), "it is locked for the one that counts");
        assert_eq!(a.seals(&sites).stuck, 0, "it cannot say that");
        assert!(a.gives_up(&sites, true).is_err());
        assert_eq!(b.secret(THREE[2].0, "ada"), Ok(Some(new("bear-3"))));
        assert_eq!(a.secret(THREE[0].0, "ada"), Ok(Some(new("tiger-1"))), "what it has open it still reads");
    }

    /// As one of two windows shows it while the other one makes another.
    #[test]
    fn a_code_counts_from_when_it_is_shown_and_the_saved_one_until_another_is_saved() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        let (a, b) = (Logins::new(tiny.clone()), Logins::new(tiny.clone()));
        a.keep(THREE[0].0, "ada", Secret::new("tiger-1".into())).unwrap();
        for it in [&a, &b] {
            opens(it, b"signed by one", &sites).unwrap();
        }
        let brings = |code: &Secret| {
            // A copy of the store as it is now, at a Hello that is another one.
            let now = Arc::new(Tiny(Mutex::new(tiny.0.lock().unwrap().clone())));
            let it = apart(now);
            opens(&it, b"signed by two", &sites).unwrap();
            it.recovers(code.words()).unwrap() && it.secret(THREE[0].0, "ada").is_ok()
        };
        let (one, two) = (a.new_code().unwrap(), b.new_code().unwrap());
        a.code_is_saved(one.words()).unwrap();
        assert!(brings(&one) && brings(&two), "the first one was saved, and the second one stands there still");
        assert_eq!(a.code(), Code::Saved);
        b.code_is_saved(two.words()).unwrap();
        assert!(!brings(&one) && brings(&two), "a newer one was saved");
        let three = a.new_code().unwrap();
        assert_eq!((brings(&two), brings(&three), a.code()), (true, true, Code::Saved), "nobody saved that one");
        // However many were shown since then, the one that is saved at last opens it, and there is room for it.
        let many: Vec<_> = (0..40).map(|_| a.new_code().unwrap()).collect();
        assert!(tiny.read(VAULT).unwrap().unwrap().len() < 1_200);
        assert!(brings(&two) && brings(&many[39]));
        a.code_is_saved(three.words()).unwrap();
        assert!(brings(&three));
        // Closed meanwhile, as when the computer locked while the code stood there.
        let four = a.new_code().unwrap();
        closes();
        a.code_is_saved(four.words()).unwrap();
        assert!(brings(&four) && !brings(&three));
        assert!(a.code_is_saved(one.words()).is_err(), "it opens nothing any more, and who saves it has to hear that");
    }

    /// The person has them in a file, and brings them once more.
    #[test]
    fn what_nothing_opens_any_more_makes_room_for_what_comes() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        let new = |words: &str| Secret::new(words.into());
        let all = Logins::new(tiny.clone());
        THREE.iter().for_each(|it| all.keep(it.0, it.1, new(it.2)).unwrap());
        opens(&all, b"signed by one", &sites).unwrap();
        let file =
            || THREE.iter().map(|it| Login { origin: it.0.into(), name: it.1.into(), secret: new("fox-9") }).collect();
        let who =
            |it: &[(&str, &str, &str)]| it.iter().map(|it| (it.0.to_owned(), it.1.to_owned())).collect::<Vec<_>>();
        closes();
        let all = apart(tiny.clone());
        let came = all.keep_all(file(), false).unwrap();
        assert_eq!(came, Took { unsure: 3, ..Took::default() }, "nobody can say now whether they open");
        opens(&all, b"signed by two", &sites).unwrap();
        all.keep(THREE[2].0, "ada", new("bear-4")).unwrap();
        let came = all.keep_all(file(), false).unwrap();
        assert_eq!(came, Took { new: who(&THREE[..2]), here: who(&THREE[2..]), ..Took::default() });
        for (it, words) in THREE.iter().zip(["fox-9", "fox-9", "bear-4"]) {
            assert_eq!(all.secret(it.0, it.1), Ok(Some(new(words))));
        }
        assert_eq!(all.seals(&sites), Counts { open: 0, locked: 3, stuck: 0 });
        // And where its key is gone, and no other one is there.
        let all = apart(tiny.clone());
        all.locks(Some(false));
        assert_eq!(all.keep_all(file(), false).unwrap().new, who(&THREE));
        assert_eq!(all.secret(THREE[0].0, "ada"), Ok(Some(new("fox-9"))));
    }

    #[test]
    fn what_comes_from_another_computer_is_locked_or_stays_away() {
        let tiny = Arc::new(Tiny::default());
        let one =
            || vec![Login { origin: THREE[0].0.into(), name: "ada".into(), secret: Secret::new("tiger-1".into()) }];
        let all = Logins::new(tiny.clone());
        assert!(all.keep_all(one(), true).is_err());
        assert!(tiny.0.lock().unwrap().is_empty());
        all.opens(b"signed by one", &[]).unwrap();
        assert_eq!(all.keep_all(one(), true).unwrap().new.len(), 1);
        assert!(!holds(&tiny, "tiger-1"));
        all.forget(THREE[0].0, "ada").unwrap();
        // Its key is gone since then.
        let all = apart(tiny.clone());
        all.locks(Some(false));
        assert!(all.keep_all(one(), true).is_err() && all.names(THREE[0].0).unwrap().is_empty());
    }

    /// Over Remote Desktop the system does not say whether the key is there.
    #[test]
    fn where_nobody_knows_of_the_key_a_saved_code_is_enough_to_lock() {
        let site = "https://a.example";
        let new = |words: &str| Secret::new(words.into());
        for saved in [false, true] {
            let tiny = Arc::new(Tiny::default());
            let all = Logins::new(tiny.clone());
            all.keep(site, "ada", new("tiger-1")).unwrap();
            opens(&all, b"signed by one", &[site.into()]).unwrap();
            let code = all.new_code().unwrap();
            if saved {
                all.code_is_saved(code.words()).unwrap();
            }
            let all = Logins::new(tiny.clone());
            all.locks(None);
            assert_eq!(all.can_seal(), saved);
            all.keep(site, "bob", new("lion-2")).unwrap();
            assert_eq!(holds(&tiny, "lion-2"), !saved);
            // Another password for one that is locked waits in memory until somebody can compare.
            assert_eq!(all.can_keep(site, "ada", &new("fox-4")), None);
            assert_eq!(opens(&all, b"signed by one", &[site.into()]), Ok(Opened::Fine));
            assert_eq!(all.lately(), [Offer { origin: site.into(), name: "ada".into(), other: true }], "{saved}");
        }
    }

    /// Of a site that needs three entries: one more is kept there and that ends in the middle, and so does what tidies up after
    /// it.
    #[test]
    fn nobody_is_lost_when_it_ends_twice() {
        let site = "https://a.example";
        let all: Vec<_> = ["ada", "bob", "eve", "kim"].into_iter().map(|it| (it, it.repeat(90))).collect();
        let begun = Arc::new(Tiny::default());
        let first = apart(Arc::new(Tight(begun.clone())));
        first.opens(b"signed by one", &[]).unwrap();
        all.iter().for_each(|(name, words)| first.keep(site, name, Secret::new(words.clone())).unwrap());
        let ends = |tiny: &Arc<Tiny>, calls, took, does: &dyn Fn(&Logins)| {
            let it = apart(Arc::new(Tight(Arc::new(Ends(tiny.clone(), AtomicUsize::new(calls), took)))));
            if it.opens(b"signed by one", &[]).is_ok() {
                does(&it);
            }
        };
        let copy = |it: &Tiny| Arc::new(Tiny(Mutex::new(it.0.lock().unwrap().clone())));
        for (one, took) in (0..24).flat_map(|n| [(n, false), (n, true)]) {
            let begun = copy(&begun);
            ends(&begun, one, took, &|it| _ = it.keep(site, "new", Secret::new("new".repeat(90))));
            for (two, took) in (0..24).flat_map(|n| [(n, false), (n, true)]) {
                let tiny = copy(&begun);
                ends(&tiny, two, took, &|it| _ = it.seals(&[site.into()]));
                let next = apart(Arc::new(Tight(tiny.clone())));
                opens(&next, b"signed by one", &[site.into()]).unwrap();
                for (name, words) in &all {
                    let is = next.secret(site, name).unwrap();
                    assert_eq!(is, Some(Secret::new(words.clone())), "{name}, ended after {one} and then {two} calls");
                }
            }
        }
    }

    #[test]
    fn a_yes_from_before_the_computer_locked_counts_from_when_it_was_asked_for() {
        let all = Logins::new(Arc::new(Tiny::default()));
        let asked = closings();
        closes();
        all.opens_since(b"signed by one", &[], asked).unwrap();
        assert!(!all.is_open());
        all.opens_since(b"signed by one", &[], closings()).unwrap();
        assert!(all.is_open());
    }

    #[test]
    fn where_the_system_does_not_say_when_the_person_goes_it_is_open_for_one_use() {
        let all = Logins::new(Arc::new(Tiny::default()));
        for (hears, stays) in [(false, false), (true, true), (false, false)] {
            all.hears(hears);
            all.opens(b"signed by one", &[]).unwrap();
            assert!(all.is_open(), "what it was opened for");
            all.was_used();
            assert_eq!(all.is_open(), stays);
        }
    }

    /// The person said yes to two of them while it was open. The computer locks before that is done.
    #[test]
    fn nothing_is_given_up_when_it_closed_meanwhile() {
        let (tiny, sites) = (Arc::new(Tiny::default()), sites());
        let all = Logins::new(tiny.clone());
        THREE.iter().for_each(|it| all.keep(it.0, it.1, Secret::new(it.2.into())).unwrap());
        opens(&all, b"signed by one", &sites).unwrap();
        let before = tiny.0.lock().unwrap().clone();
        closes();
        assert!(all.gives_up(&sites, true).is_err());
        assert_eq!(*tiny.0.lock().unwrap(), before);
        // Nor where nobody said that its key is gone, or another window has it open.
        assert!(all.gives_up(&sites, false).is_err());
        let other = Logins::new(tiny.clone());
        opens(&other, b"signed by one", &sites).unwrap();
        all.locks(Some(false));
        assert!(all.gives_up(&sites, false).is_err());
        assert_eq!(*tiny.0.lock().unwrap(), before);
    }

    #[test]
    fn a_password_that_was_typed_while_it_was_closed_is_asked_about_when_it_opens() {
        let (tiny, site) = (Arc::new(Tiny::default()), "https://a.example");
        let new = |words: &str| Secret::new(words.into());
        let all = Logins::new(tiny.clone());
        for name in ["ada", "bob", "eve"] {
            all.keep(site, name, new("tiger-1")).unwrap();
        }
        opens(&all, b"signed by one", &[site.into()]).unwrap();
        let all = Logins::new(tiny.clone());
        assert_eq!(all.can_keep(site, "ada", &new("lion-1")), None, "nobody can say yet whether it is another");
        assert_eq!(all.can_keep(site, "ada", &new("lion-2")), None);
        assert_eq!(all.can_keep(site, "bob", &new("tiger-1")), None);
        assert_eq!(all.can_keep(site, "eve", &new("bear-3")), None);
        assert!(all.lately().is_empty(), "it is closed");
        assert!(!holds(&tiny, "lion"));
        opens(&all, b"signed by one", &[site.into()]).unwrap();
        let offer = |name: &str| Offer { origin: site.into(), name: name.into(), other: true };
        assert_eq!(all.lately(), [offer("ada"), offer("eve")]);
        all.keeps_lately(&offer("ada"), true).unwrap();
        all.keeps_lately(&offer("eve"), false).unwrap();
        assert!(all.lately().is_empty());
        for (name, words) in [("ada", "lion-2"), ("bob", "tiger-1"), ("eve", "tiger-1")] {
            assert_eq!(all.secret(site, name), Ok(Some(new(words))), "{name}");
        }
        assert!(!holds(&tiny, "lion-2"));
    }

    /// The computer locks, and every window asks again. What is new is sealed all the same.
    #[test]
    fn what_was_opened_closes_with_the_computer_in_every_window() {
        let (tiny, site) = (Arc::new(Tiny::default()), "https://a.example");
        let new = |words: &str| Secret::new(words.into());
        let windows = [Logins::new(tiny.clone()), Logins::new(tiny.clone())];
        windows[0].keep(site, "ada", new("tiger-1")).unwrap();
        for all in &windows {
            assert_eq!(opens(&all, b"signed by one", &[site.into()]), Ok(Opened::Fine));
            assert_eq!(all.secret(site, "ada"), Ok(Some(new("tiger-1"))));
        }
        let before = closings();
        // From the thread on which the system says it.
        std::thread::spawn(closes).join().unwrap();
        assert!(closings() > before);
        for all in &windows {
            assert!(!all.is_open() && all.can_seal());
            assert_eq!(all.secret(site, "ada"), Err(LOCKED.into()));
        }
        windows[1].keep(site, "bob", new("lion-2")).unwrap();
        assert_eq!(opens(&windows[1], b"signed by one", &[site.into()]), Ok(Opened::Fine));
        assert_eq!(windows[1].secret(site, "bob"), Ok(Some(new("lion-2"))));
        assert!(!windows[0].is_open(), "each asks by itself");
    }

    /// The computer locks while what was opened is still looked through.
    struct Locks(Tiny);

    impl Keys for Locks {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            closes();
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.write(of, bytes)
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn a_yes_from_before_the_computer_locked_opens_nothing_after_it() {
        let all = Logins::new(Arc::new(Locks(Tiny::default())));
        assert_eq!(opens(&all, b"signed by one", &["https://a.example".into()]), Ok(Opened::Fine));
        assert!(!all.is_open());
    }

    #[test]
    fn another_hello_opens_nothing_and_takes_nothing_away() {
        let tiny = Arc::new(Tiny::default());
        let (site, new) = ("https://a.example", |words: &str| Secret::new(words.into()));
        let all = Logins::new(tiny.clone());
        opens(&all, b"signed by one", &[]).unwrap();
        all.keep(site, "ada", new("tiger-1")).unwrap();
        all.keep(site, "bob", new("lion-2")).unwrap();
        let before = tiny.0.lock().unwrap()[site].clone();
        closes();
        let all = Logins::new(tiny.clone());
        assert_eq!(opens(&all, b"signed by another", &[site.into()]), Ok(Opened::Reset), "the person has to hear it");
        assert_eq!(all.secret(site, "ada"), Err(OTHER.into()));
        assert_eq!(tiny.0.lock().unwrap()[site], before, "the first one opens it still, should it come back");
        all.keep(site, "ada", new("tiger-3")).unwrap();
        assert_eq!([all.secret(site, "ada"), all.secret(site, "bob")], [Ok(Some(new("tiger-3"))), Err(OTHER.into())]);
    }

    /// Another program puts its own half there, and reads what is kept until Hello is asked again.
    #[test]
    fn a_half_that_is_not_ours_is_told_from_another_hello() {
        let (site, new) = ("https://a.example", |words: &str| Secret::new(words.into()));
        let theirs = Own::new().unwrap();
        let tiny = Arc::new(Tiny::default());
        let all = Logins::new(tiny.clone());
        opens(&all, b"signed by one", &[]).unwrap();
        all.keep(site, "ada", new("tiger-1")).unwrap();
        let mut vault: Value = serde_json::from_slice(&tiny.read(VAULT).unwrap().unwrap()).unwrap();
        vault["lock"] = BASE64.encode(theirs.lock().bytes()).into();
        tiny.write(VAULT, vault.to_string().as_bytes()).unwrap();
        let all = Logins::new(tiny.clone());
        all.keep(site, "bob", new("lion-2")).unwrap();
        assert_eq!(opens(&all, b"signed by one", &[site.into()]), Ok(Opened::Changed));
        assert_eq!([all.secret(site, "ada"), all.secret(site, "bob")], [Ok(Some(new("tiger-1"))), Err(OTHER.into())]);
        // It is mended with that.
        assert_eq!(Logins::new(tiny.clone()).opens(b"signed by one", &[site.into()]), Ok(Opened::Fine));
        // A whole vault of theirs, for which they know what Hello signs as little as anybody.
        let mut whole = Vault::new(&theirs);
        whole.takes_hello(&theirs, b"signed by nobody").unwrap();
        let mut whole: Value = serde_json::from_slice(&whole.bytes().unwrap()).unwrap();
        whole["by"][0]["of"] = vault["by"][0]["of"].clone();
        tiny.write(VAULT, whole.to_string().as_bytes()).unwrap();
        assert_eq!(Logins::new(tiny).opens(b"signed by one", &[site.into()]), Ok(Opened::Changed));
        // And beside what an older Nova sealed.
        let tiny = Arc::new(Tiny::default());
        older(&tiny, b"signed by one");
        tiny.write(LOCK, theirs.lock().bytes()).unwrap();
        assert_eq!(Logins::new(tiny).opens(b"signed by one", &sites()), Ok(Opened::Changed));
    }

    /// What lies open says nothing of who put the half there: it can have had no turn with the Hello before.
    #[test]
    fn one_that_lies_open_is_no_sign_of_a_change() {
        let (tiny, site) = (Arc::new(Tiny::default()), "https://a.example");
        Logins::new(tiny.clone()).keep(site, "ada", Secret::new("tiger-1".into())).unwrap();
        tiny.write(LOCK, Key::of(b"signed by one").lock().bytes()).unwrap();
        let all = Logins::new(tiny);
        assert_eq!(opens(&all, b"signed by two", &[site.into()]), Ok(Opened::Reset));
        assert_eq!(all.secret(site, "ada"), Ok(Some(Secret::new("tiger-1".into()))));
    }

    #[test]
    fn what_came_with_the_sign_in_and_lasts_is_its_mark() {
        let cookie = |name: &str, value: &str, deep: bool, expires: f64| json!({ "name": name, "value": value, "httpOnly": deep, "session": expires < 0.0, "expires": expires, "domain": "a.example", "size": 3 });
        let before = json!({ "cookies": [cookie("lang", "en", false, 9e9), cookie("sid", "old", true, -1.0)] });
        let mut it = Signing::default();
        it.before = it.cookies(&before);
        let after = json!({ "cookies": [cookie("lang", "en", false, 9e9), cookie("sid", "new", true, -1.0),
            cookie("bot", "x", true, 1800.0), cookie("seen", "1", false, 9e9)] });
        assert_eq!(it.marks(&after, 0.0), ["sid"]);
        assert!(has_marks(&after, &["sid".into()]) && !has_marks(&json!({ "cookies": [] }), &["sid".into()]));
        let last = lasting(&after, 100.0);
        assert_eq!(last.len(), 1, "only what would go with the engine");
        assert_eq!(
            (&last[0]["url"], &last[0]["domain"], &last[0]["expires"]),
            (&json!("http://a.example/"), &Value::Null, &json!(100.0 + LASTS))
        );
    }
}
