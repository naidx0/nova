//! Names and passwords of the person. They lie in the key store of the system and nowhere else, on a Mac in a file that
//! only its chip opens. The window hears that one is there and by which name, and never what it is: it goes from the page
//! into the store, and from there back into a page of the same site when the person presses.

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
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
    /// Another Hello sealed what is there. It stays as it is, and nobody opens it any more.
    Another,
    /// The same Hello, and yet the half that seals is not its own: somebody put theirs there, and what was kept since Hello
    /// was asked last opens for them.
    Changed,
}

const LOCKED: &str = concat!(hello!(), " sealed this password and did not open it. Write it yourself.");
const OTHER: &str = concat!("Another ", hello!(), " sealed this password. Write it yourself, and keep it again.");

/// One entry for each site, with everybody who signs in there. A site is an origin here: the scheme, the name and the
/// port, so that nothing goes to one that only looks like it. Only what was kept before a site had a lock goes to the same one
/// behind it. Once Windows Hello was asked every password in it is sealed.
/// The names are not: they are shown before anybody asks for a password. Copies of this are the same one.
#[derive(Clone)]
pub struct Logins(Rc<Both>);

struct Both {
    keys: Rc<dyn Keys>,
    /// Since Hello was asked, until the person goes or Nova closes.
    key: Arc<Place>,
}

/// Where a key can lie.
type Place = Mutex<Option<Arc<Key>>>;

/// That of each window.
static PLACES: Mutex<Vec<Weak<Place>>> = Mutex::new(vec![]);
static CLOSINGS: AtomicU64 = AtomicU64::new(0);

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

/// Beside the sites lies the half that seals. No site has such a name.
const LOCK: &str = "lock";

enum Kept {
    Open(Secret),
    Sealed(Vec<u8>),
    /// On its way from one to the other. Nobody has read back yet that the sealed one is there and opens, so the open one
    /// counts. An older Nova takes it for a sealed one.
    Both(Secret, Vec<u8>),
}

impl Kept {
    fn is_open(&self) -> bool {
        !matches!(self, Self::Sealed(_))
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
    },
}

impl<'a> Line<'a> {
    fn of(kept: &'a Kept) -> Self {
        match kept {
            Kept::Open(secret) => Self::Open(secret.words()),
            Kept::Sealed(bytes) => Self::Sealed { sealed: BASE64.encode(bytes), open: None },
            Kept::Both(secret, bytes) => Self::Sealed { sealed: BASE64.encode(bytes), open: Some(secret.words()) },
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

impl Logins {
    pub fn new(keys: Rc<dyn Keys>) -> Self {
        let key = Arc::default();
        held(&PLACES).push(Arc::downgrade(&key));
        Self(Rc::new(Both { keys, key }))
    }

    /// For as long as one thing takes: who holds it does not keep it from closing.
    fn key(&self) -> Option<Arc<Key>> {
        held(&self.0.key).clone()
    }

    fn lock(&self) -> Result<Option<Lock>, String> {
        if let Some(key) = self.key() {
            return Ok(Some(key.lock()));
        }
        // One that cannot be read is no reason to write a password down open.
        self.0.keys.read(LOCK)?.map(|bytes| Lock::read(&bytes).ok_or_else(|| NO_ANSWER.into())).transpose()
    }

    /// Hello was asked since the person came, so everything opens without another question.
    pub fn is_open(&self) -> bool {
        self.key().is_some()
    }

    /// Asks the person, for what `opens` wants. `then` is called on another thread.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn asks(&self, then: impl FnOnce(Hello) + Send + 'static) {
        crate::hears_them_go();
        #[cfg(windows)]
        crate::win::hello_signs(then);
        #[cfg(target_os = "macos")]
        crate::mac::hello_signs(&*self.0.keys, then);
    }

    /// What is new can be sealed without asking.
    pub fn can_seal(&self) -> bool {
        matches!(self.lock(), Ok(Some(_)))
    }

    /// Something at this site is not sealed. One that cannot be read says so itself.
    pub fn lies_open(&self, origin: &str) -> bool {
        self.all(origin).is_ok_and(|all| all.iter().any(|it| it.1.is_open()))
    }

    /// With what Hello signed. What lies open at these sites is sealed now. A site that cannot be read keeps no other from
    /// opening: its turn comes with the next time.
    pub fn opens(&self, signed: &[u8], origins: &[String]) -> Result<Opened, String> {
        let (key, closed) = (Key::of(signed), closings());
        let lock = key.lock();
        let before = self.0.keys.read(LOCK)?;
        let same = before.as_ref().is_some_and(|it| it.as_slice() == lock.bytes());
        let opened = match before {
            Some(_) if !same && self.is_ours(&key, origins) => Opened::Changed,
            Some(_) if !same => Opened::Another,
            _ => Opened::Fine,
        };
        if !same {
            self.0.keys.write(LOCK, lock.bytes())?;
        }
        *held(&self.0.key) = Some(key.into());
        self.seals(origins);
        if closings() != closed {
            held(&self.0.key).take();
        }
        Ok(opened)
    }

    /// This key sealed something there. What lies open counts too: Nova leaves nothing open beside a half of its own.
    fn is_ours(&self, key: &Key, origins: &[String]) -> bool {
        origins.iter().filter_map(|origin| Some((origin, self.all(origin).ok()?))).any(|(origin, all)| {
            all.iter().any(|(name, kept)| match kept {
                Kept::Open(_) => true,
                Kept::Sealed(bytes) | Kept::Both(_, bytes) => key.open(bytes, &place(origin, name)).is_some(),
            })
        })
    }

    /// What lies open at these sites is sealed, once Hello was asked. What the store has no room for stays as it is, keeps no
    /// other from it, and its turn comes again.
    fn seals(&self, origins: &[String]) {
        let Some(key) = &self.key() else { return };
        let open = |origin: &String| {
            let all = self.all(origin).ok().filter(|all| all.iter().any(|it| it.1.is_open()))?;
            Some((origin.clone(), all))
        };
        // Where the store takes only so much for one site, one after the other needs the least room.
        for (origin, all) in self.sealed(key, origins.iter().filter_map(open).collect(), None) {
            for (name, _) in all.iter().filter(|it| it.1.is_open()) {
                let Ok(now) = self.all(&origin) else { break };
                self.sealed(key, vec![(origin.clone(), now)], Some(name));
            }
        }
    }

    /// The sealed one is written beside the open one and read back, and only when it opens the open one goes. So nothing is
    /// lost wherever that ends. `only`: nobody but them. Gives those for which the store had no room.
    fn sealed(&self, key: &Key, mut each: Vec<(String, All)>, only: Option<&str>) -> Vec<(String, All)> {
        let lock = key.lock();
        for (origin, all) in &mut each {
            for (name, kept) in all.iter_mut().filter(|it| only.is_none_or(|only| it.0 == only)) {
                if let Kept::Open(secret) | Kept::Both(secret, _) = kept
                    && let Some(sealed) = lock.seal(secret.words().as_bytes(), &place(origin, name))
                {
                    *kept = Kept::Both(secret.clone(), sealed);
                }
            }
        }
        let lost = self.put_all(&each).unwrap_or_else(|_| (0..each.len()).collect());
        let (mut left, mut done) = (vec![], vec![]);
        for (n, (origin, all)) in each.into_iter().enumerate() {
            if lost.contains(&n) {
                left.push((origin, all));
                continue;
            }
            let Ok(mut all) = self.all(&origin) else { continue };
            let mut any = false;
            for (name, kept) in &mut all {
                let Kept::Both(secret, sealed) = kept else { continue };
                if key.open(sealed, &place(&origin, name)).is_some_and(|it| *it == secret.words().as_bytes()) {
                    (*kept, any) = (Kept::Sealed(std::mem::take(sealed)), true);
                }
            }
            if any {
                done.push((origin, all));
            }
        }
        // Where this does not get there both lie there, and the next time begins anew.
        _ = self.put_all(&done);
        left
    }

    fn all(&self, origin: &str) -> Result<All, String> {
        let Some(bytes) = self.0.keys.read(origin)? else { return Ok(vec![]) };
        let all: Vec<(String, Value)> = serde_json::from_slice(&bytes).map_err(|_| NO_ANSWER)?;
        let kept = |it: Value| match it {
            Value::String(words) => Some(Kept::Open(Secret::new(words))),
            mut it => {
                let sealed = BASE64.decode(it["sealed"].as_str()?).ok()?;
                Some(match it["open"].take() {
                    Value::String(words) => Kept::Both(Secret::new(words), sealed),
                    _ => Kept::Sealed(sealed),
                })
            }
        };
        all.into_iter()
            .map(|(name, it)| Some((name, kept(it)?)))
            .collect::<Option<All>>()
            .ok_or_else(|| NO_ANSWER.into())
    }

    fn put(&self, origin: &str, all: &All) -> Result<(), String> {
        if all.is_empty() { self.0.keys.remove(origin) } else { self.0.keys.write(origin, &Self::bytes(all)?) }
    }

    /// Gives those that had no room, by their place.
    fn put_all(&self, each: &[(String, All)]) -> Result<Vec<usize>, String> {
        let bytes = each.iter().map(|(origin, all)| Ok((origin.clone(), Self::bytes(all)?)));
        let bytes = bytes.collect::<Result<Vec<_>, String>>()?;
        if bytes.is_empty() { Ok(vec![]) } else { self.0.keys.write_all(&bytes) }
    }

    fn bytes(all: &All) -> Result<Zeroizing<Vec<u8>>, String> {
        let all: Vec<_> = all.iter().map(|(name, kept)| (name, Line::of(kept))).collect();
        Ok(Zeroizing::new(serde_json::to_vec(&all).map_err(|_| NO_ROOM)?))
    }

    /// Who signs in there, the last one that was kept first.
    pub fn names(&self, origin: &str) -> Result<Vec<String>, String> {
        Ok(self.all(origin)?.into_iter().map(|(name, _)| name).collect())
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
        let kept = Self::kept(self.lock()?, origin, name, secret)?;
        let mut all = self.all(origin)?;
        all.retain(|(other, _)| other != name);
        all.insert(0, (name.into(), kept));
        self.put(origin, &all)?;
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
    /// saved once, so it stays. Gives where and for whom one is new, and how many had no room: some key stores take only so
    /// much for one site. An error: none of them is kept.
    pub fn keep_all(&self, new: Vec<Login>) -> Result<(Vec<(String, String)>, usize), String> {
        let lock = self.lock()?;
        let (mut each, mut came) = (std::collections::BTreeMap::<String, (All, bool)>::new(), vec![]);
        for Login { origin, name, secret } in new {
            let all = match each.entry(origin.clone()) {
                std::collections::btree_map::Entry::Occupied(it) => it.into_mut(),
                std::collections::btree_map::Entry::Vacant(it) => it.insert((self.all(&origin)?, false)),
            };
            if !all.0.iter().any(|(other, _)| *other == name) {
                let kept = Self::kept(lock, &origin, &name, secret)?;
                all.0.push((name.clone(), kept));
                all.1 = true;
                came.push((origin, name));
            }
        }
        each.retain(|_, all| all.1);
        let each: Vec<_> = each.into_iter().map(|(origin, all)| (origin, all.0)).collect();
        let lost = self.put_all(&each)?;
        let lost: Vec<_> = lost.into_iter().filter_map(|n| each.get(n)).map(|it| &it.0).collect();
        let many = came.len();
        came.retain(|(origin, _)| !lost.contains(&origin));
        let left = many - came.len();
        Ok((came, left))
    }

    pub fn forget(&self, origin: &str, name: &str) -> Result<(), String> {
        let mut all = self.all(origin)?;
        all.retain(|(other, _)| other != name);
        self.put(origin, &all)?;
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
        let Some((_, kept)) = self.all(origin)?.into_iter().find(|(other, _)| other == name) else { return Ok(None) };
        let sealed = match kept {
            Kept::Open(secret) | Kept::Both(secret, _) => {
                // Nobody knew of this site when Hello was asked, or it had no turn.
                self.seals(&[origin.to_owned()]);
                return Ok(Some(secret));
            }
            Kept::Sealed(bytes) => bytes,
        };
        let words = self.key().ok_or(LOCKED)?.open(&sealed, &place(origin, name)).ok_or(OTHER)?;
        let words = std::str::from_utf8(&words).map_err(|_| OTHER)?;
        Ok(Some(Secret::new(words.into())))
    }

    /// Somebody signed in there with this, and the site took it. `None`: nothing is offered, as it is kept already. Neither is
    /// what is sealed for this very origin until Hello opens it: it is kept, and nobody can say yet whether it is another. One
    /// from before the lock that is still sealed is asked about all the same, or a new password would be lost. Else it can be
    /// kept, and `true` where that name has another password until now.
    pub(crate) fn can_keep(&self, origin: &str, name: &str, secret: &Secret) -> Option<bool> {
        let kept = match self.own(origin, name) {
            Ok(None) => before_its_lock(origin).and_then(|before| self.own(&before, name).ok()?),
            Ok(own) => own,
            // Nobody opens the one that is there any more.
            Err(why) => return (why == OTHER).then_some(true),
        };
        if kept.as_ref() == Some(secret) { None } else { Some(kept.is_some()) }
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
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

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
    struct Tiny(RefCell<BTreeMap<String, Vec<u8>>>);

    impl Keys for Tiny {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            Ok(self.0.borrow().get(of).cloned().map(Zeroizing::new))
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.borrow_mut().insert(of.into(), bytes.into());
            Ok(())
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.borrow_mut().remove(of);
            Ok(())
        }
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
        let tiny = Rc::new(Tiny::default());
        let all = Logins::new(tiny.clone());
        let site = "https://a.example";
        let new = |words: &str| Secret::new(words.into());
        all.keep(site, "ada", new("one")).unwrap();
        all.keep(site, "bob", new("two")).unwrap();
        all.keep(site, "ada", new("three")).unwrap();
        assert_eq!(all.names(site).unwrap(), ["ada", "bob"]);
        assert_eq!(all.secret(site, "ada").unwrap(), Some(new("three")));
        assert_eq!(all.secret("http://a.example", "ada").unwrap(), None, "another scheme is another site");
        assert_eq!(tiny.0.borrow().len(), 1);
        all.forget(site, "ada").unwrap();
        all.forget(site, "bob").unwrap();
        assert!(tiny.0.borrow().is_empty(), "nothing stays of a site without anybody");
        assert_eq!(format!("{:?}", new("three")), "(hidden)");
    }

    /// Another browser kept it when the site had no lock. Its page has one now, and that is where one signs in.
    #[test]
    fn what_was_kept_before_a_site_had_a_lock_is_offered_behind_it_and_never_the_other_way() {
        let all = Logins::new(Rc::new(Tiny::default()));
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
        let all = Logins::new(Rc::new(Tiny::default()));
        let (old, now) = ("http://a.example", "https://a.example");
        all.keep(old, "ada", Secret::new("one".into())).unwrap();
        assert_eq!(all.opens(b"what Hello signed", &[old.into()]), Ok(Opened::Fine));
        assert_eq!(all.secret(now, "ada").unwrap(), Some(Secret::new("one".into())));
    }

    /// It can add somebody, and never take away what is kept behind the lock.
    #[test]
    fn what_was_kept_before_a_site_had_a_lock_and_opens_for_nobody_takes_nothing_away() {
        let new = |words: &str| Secret::new(words.into());
        let (old, now) = ("http://a.example", "https://a.example");
        let all = Logins::new(Rc::new(Shut(Tiny::default(), old)));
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
        let tiny = Rc::new(Tiny::default());
        let all = Logins::new(tiny.clone());
        all.keep(old, "ada", new("one")).unwrap();
        for (name, secret, offered) in [("ada", "one", None), ("ada", "two", Some(true)), ("bob", "two", Some(false))] {
            assert_eq!(all.can_keep(now, name, &new(secret)), offered, "{name} {secret}");
        }
        // Hello sealed it, and was not asked since Nova began.
        assert_eq!(all.opens(b"what Hello signed", &[old.into()]), Ok(Opened::Fine));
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
        tiny.0.borrow().values().any(|it| it.windows(words.len()).any(|part| part == words.as_bytes()))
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
        let tiny = Rc::new(Tiny::default());
        let (site, new) = ("https://a.example", |words: &str| Secret::new(words.into()));
        let all = Logins::new(tiny.clone());
        all.keep(site, "ada", new("tiger-1")).unwrap();
        assert!(holds(&tiny, "tiger-1") && !all.can_seal(), "without Hello it is as it was");
        // What was there before is sealed with it.
        assert_eq!(all.opens(b"signed by one", &[site.into(), "https://b.example".into()]), Ok(Opened::Fine));
        assert!(!holds(&tiny, "tiger-1") && holds(&tiny, "ada") && all.is_open());
        assert_eq!(all.secret(site, "ada"), Ok(Some(new("tiger-1"))));

        // Nova begins again. What is new is sealed without asking, and nothing opens before.
        let all = Logins::new(tiny.clone());
        assert!(all.can_seal() && !all.is_open());
        all.keep(site, "bob", new("lion-2")).unwrap();
        assert!(!holds(&tiny, "lion-2"));
        assert_eq!(all.names(site).unwrap(), ["bob", "ada"]);
        assert_eq!([all.secret(site, "ada"), all.secret(site, "bob")], [Err(LOCKED.into()), Err(LOCKED.into())]);
        assert_eq!(all.opens(b"signed by one", &[site.into()]), Ok(Opened::Fine));
        assert_eq!(
            [all.secret(site, "ada"), all.secret(site, "bob")],
            [Ok(Some(new("tiger-1"))), Ok(Some(new("lion-2")))]
        );
        // One entry cannot be laid into the place of another.
        let there = tiny.0.borrow()[site].clone();
        tiny.0.borrow_mut().insert("https://evil.example".into(), there);
        assert_eq!(all.secret("https://evil.example", "ada"), Err(OTHER.into()));
    }

    /// The person showed that it is them. One entry that the key store does not give is no reason to open nothing.
    #[test]
    fn a_site_that_cannot_be_read_keeps_no_other_from_opening() {
        let (shut, site) = ("https://a.example", "https://b.example");
        let keys = Rc::new(Shut(Tiny::default(), shut));
        let all = Logins::new(keys.clone());
        all.keep(site, "ada", Secret::new("tiger-1".into())).unwrap();
        assert_eq!(all.opens(b"signed by one", &[shut.into(), site.into()]), Ok(Opened::Fine));
        assert!(!holds(&keys.0, "tiger-1"), "what stands behind it in the row is sealed too");
        assert_eq!(all.secret(site, "ada"), Ok(Some(Secret::new("tiger-1".into()))));
        assert!(all.names(shut).is_err(), "and nobody calls it empty");
    }

    /// Nova ends in the middle: this many calls are still heard. `took`: the last one was, and nobody heard back.
    struct Ends(Rc<Tiny>, Cell<usize>, bool);

    impl Ends {
        fn hears<T>(&self, does: impl Fn() -> Result<T, String>) -> Result<T, String> {
            let left = self.1.get();
            self.1.set(left.saturating_sub(1));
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

    /// The sealed one is there and opens before the open one goes.
    #[test]
    fn nothing_that_is_kept_is_lost_wherever_the_sealing_ends() {
        let all = [
            ("https://a.example", "ada", "tiger-1"),
            ("https://a.example", "bob", "lion-2"),
            ("https://b.example", "ada", "bear-3"),
        ];
        let sites = ["https://a.example".to_owned(), "https://b.example".to_owned()];
        let mut beside = false;
        for (calls, took) in (0..60).flat_map(|n| [(n, false), (n, true)]) {
            let tiny = Rc::new(Tiny::default());
            let open = Logins::new(tiny.clone());
            all.iter().for_each(|it| open.keep(it.0, it.1, Secret::new(it.2.into())).unwrap());
            _ = Logins::new(Rc::new(Ends(tiny.clone(), Cell::new(calls), took))).opens(b"signed by one", &sites);
            let at = format!("after {calls} calls, {took}");
            for site in &sites {
                // What each published Nova since 0.0.3 makes of it: words that it fills in, or sealed ones that it asks Hello for.
                let lines: Vec<(String, Value)> = serde_json::from_slice(&tiny.read(site).unwrap().unwrap()).unwrap();
                assert!(lines.iter().all(|it| it.1.is_string() || it.1["sealed"].is_string()), "{at}");
                beside |= lines.iter().any(|it| it.1.is_object()) && holds(&tiny, "lion-2");
            }
            let next = Logins::new(tiny.clone());
            assert_eq!(next.names(&sites[0]).unwrap(), ["bob", "ada"], "{at}");
            assert_eq!(next.opens(b"signed by one", &sites), Ok(Opened::Fine), "{at}");
            for (site, name, words) in all {
                assert_eq!(next.secret(site, name), Ok(Some(Secret::new(words.into()))), "{at}");
                assert!(!holds(&tiny, words), "{at}: the next time goes on with it");
            }
        }
        assert!(beside, "both lie there until the sealed one was read back");
    }

    /// Writes down something else than it was given, and says that all is well.
    struct Wrong(Tiny);

    impl Keys for Wrong {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            let words = String::from_utf8_lossy(bytes).replace("\"sealed\":\"", "\"sealed\":\"AAAA");
            self.0.write(of, if of == LOCK { bytes } else { words.as_bytes() })
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn the_open_one_stays_when_what_was_read_back_does_not_open() {
        let (keys, site) = (Rc::new(Wrong(Tiny::default())), "https://a.example");
        let all = Logins::new(keys);
        all.keep(site, "ada", Secret::new("tiger-1".into())).unwrap();
        all.opens(b"signed by one", &[site.into()]).unwrap();
        assert_eq!(all.secret(site, "ada"), Ok(Some(Secret::new("tiger-1".into()))));
    }

    /// As in Windows, where an entry takes only so much, and a sealed one is longer.
    struct Tight(Tiny);

    impl Keys for Tight {
        fn read(&self, of: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
            self.0.read(of)
        }
        fn write(&self, of: &str, bytes: &[u8]) -> Result<(), String> {
            if bytes.len() > 400 { Err(NO_ROOM.into()) } else { self.0.write(of, bytes) }
        }
        fn remove(&self, of: &str) -> Result<(), String> {
            self.0.remove(of)
        }
    }

    #[test]
    fn a_site_with_too_many_keeps_all_and_holds_up_no_other() {
        let (keys, full, next) = (Rc::new(Tight(Tiny::default())), "https://a.example", "https://b.example");
        let all = Logins::new(keys.clone());
        let words = |n: usize| format!("tiger-{n}");
        (0..8).for_each(|n| all.keep(full, &format!("ada{n}"), Secret::new(words(n))).unwrap());
        all.keep(next, "bob", Secret::new("lion-2".into())).unwrap();
        assert_eq!(all.opens(b"signed by one", &[full.into(), next.into()]), Ok(Opened::Fine));
        let open = (0..8).filter(|n| holds(&keys.0, &words(*n))).count();
        assert!((1..7).contains(&open), "as many as there is room for are sealed, {open} are not");
        for n in 0..8 {
            assert_eq!(all.secret(full, &format!("ada{n}")), Ok(Some(Secret::new(words(n)))));
        }
        assert!(!holds(&keys.0, "lion-2"), "what stands behind it is sealed");
    }

    /// The computer locks, and every window asks again. What is new is sealed all the same.
    #[test]
    fn what_was_opened_closes_with_the_computer_in_every_window() {
        let (tiny, site) = (Rc::new(Tiny::default()), "https://a.example");
        let new = |words: &str| Secret::new(words.into());
        let windows = [Logins::new(tiny.clone()), Logins::new(tiny.clone())];
        windows[0].keep(site, "ada", new("tiger-1")).unwrap();
        for all in &windows {
            assert_eq!(all.opens(b"signed by one", &[site.into()]), Ok(Opened::Fine));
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
        assert_eq!(windows[1].opens(b"signed by one", &[site.into()]), Ok(Opened::Fine));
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
        let all = Logins::new(Rc::new(Locks(Tiny::default())));
        assert_eq!(all.opens(b"signed by one", &["https://a.example".into()]), Ok(Opened::Fine));
        assert!(!all.is_open());
    }

    /// Nobody named its site when Hello was asked. It is opened now, and Hello was.
    #[test]
    fn what_lies_open_is_sealed_when_it_is_opened_anyway() {
        let (tiny, site) = (Rc::new(Tiny::default()), "https://a.example");
        let all = Logins::new(tiny.clone());
        all.keep(site, "ada", Secret::new("tiger-1".into())).unwrap();
        assert_eq!(all.opens(b"signed by one", &[]), Ok(Opened::Fine));
        for _ in 0..2 {
            assert_eq!(all.secret(site, "ada"), Ok(Some(Secret::new("tiger-1".into()))));
            assert!(!holds(&tiny, "tiger-1"));
        }
    }

    #[test]
    fn another_hello_opens_nothing_and_takes_nothing_away() {
        let tiny = Rc::new(Tiny::default());
        let (site, new) = ("https://a.example", |words: &str| Secret::new(words.into()));
        let all = Logins::new(tiny.clone());
        all.opens(b"signed by one", &[]).unwrap();
        all.keep(site, "ada", new("tiger-1")).unwrap();
        all.keep(site, "bob", new("lion-2")).unwrap();
        let before = tiny.0.borrow()[site].clone();
        let all = Logins::new(tiny.clone());
        assert_eq!(all.opens(b"signed by another", &[site.into()]), Ok(Opened::Another), "the person has to hear it");
        assert_eq!(all.secret(site, "ada"), Err(OTHER.into()));
        assert_eq!(tiny.0.borrow()[site], before, "the first one opens it still, should it come back");
        all.keep(site, "ada", new("tiger-3")).unwrap();
        assert_eq!([all.secret(site, "ada"), all.secret(site, "bob")], [Ok(Some(new("tiger-3"))), Err(OTHER.into())]);
    }

    /// Another program puts its own half there, and reads what is kept until Hello is asked again.
    #[test]
    fn a_half_that_is_not_ours_is_told_from_another_hello() {
        let (site, new) = ("https://a.example", |words: &str| Secret::new(words.into()));
        let theirs = Key::of(b"signed by nobody");
        let begins = |tiny: &Rc<Tiny>, half: &[u8]| {
            tiny.write(LOCK, half).unwrap();
            Logins::new(tiny.clone())
        };
        let tiny = Rc::new(Tiny::default());
        let all = Logins::new(tiny.clone());
        all.opens(b"signed by one", &[]).unwrap();
        all.keep(site, "ada", new("tiger-1")).unwrap();
        let all = begins(&tiny, theirs.lock().bytes());
        all.keep(site, "bob", new("lion-2")).unwrap();
        assert_eq!(all.opens(b"signed by one", &[site.into()]), Ok(Opened::Changed));
        assert_eq!([all.secret(site, "ada"), all.secret(site, "bob")], [Ok(Some(new("tiger-1"))), Err(OTHER.into())]);
        // It is mended with that, also where nothing that anybody could seal with stood there.
        assert_eq!(Logins::new(tiny.clone()).opens(b"signed by one", &[site.into()]), Ok(Opened::Fine));
        let all = begins(&tiny, b"nothing");
        assert!(!all.can_seal());
        assert_eq!(all.opens(b"signed by one", &[site.into()]), Ok(Opened::Changed));
        assert!(all.can_seal());
        // It was there before Hello was ever asked.
        let tiny = Rc::new(Tiny::default());
        Logins::new(tiny.clone()).keep(site, "ada", new("tiger-1")).unwrap();
        let all = begins(&tiny, theirs.lock().bytes());
        assert_eq!(all.opens(b"signed by one", &[site.into()]), Ok(Opened::Changed));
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
