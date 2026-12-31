//! Keeps the programs of the agents up to date, so that nobody has to think of it. Once a day it looks what there is, and
//! takes it while nothing of that program runs. How one is changed without ever being half there: `nova_agents::updates`.
//!
//! Only what came by a way that Nova knows is changed: `managers`, and `nova_agents::makers` for the installers of the makers. Of any
//! other program nobody can say what is newer and could be had, so nothing is said about it.
//!
//! Where nobody wants updates by themselves Nova looks once a day all the same, and only says what there is.
//!
//! No program is changed while anything holds it. Who that can be, and what ends the wait:
//! - Nova itself, which asks it something. Its answer does, or the end of the time it has for that, and nobody hears of it:
//!   see `Gate` and `runs::gone`.
//! - A session that works or has left something running, and so a helper, a routine and a room. Their end does. They are named.
//! - A session that only rests. It is told to let go, and is waited for: see `Order::Goes`.
//! - Whoever Nova did not start: a terminal, another Nova, a program that goes on without a window. Their end does, and Nova
//!   only looks again.

mod before;
mod launched;
mod managers;

use crate::{Host, health, turn::Order};
use managers::{Put, Says};
use nova_agents::{
    Agent, makers,
    process::{self, Program},
    runs::{self, Who},
    updates::{Release, Took, later, pick},
};
use nova_model::{AgentInfo, Down, Mark, Ms, Renewal, ThingId, of_account};
use nova_store::{Keep, now};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    future::poll_fn,
    io::{BufReader, Read},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    pin::pin,
    sync::Arc,
    task::Poll,
    time::Duration,
};
use tokio::{
    sync::{Mutex, RwLock, RwLockWriteGuard, oneshot},
    task::spawn_blocking,
    time::{sleep, timeout},
};
use uuid::Uuid;

const KIND: &str = "renewed";
const HOUR: Ms = 3_600_000;
const DAY: Ms = 24 * HOUR;
/// For a program to say its version. The first time whatever looks for viruses reads all of it.
const SAYS: Duration = Duration::from_secs(60);
/// Whoever begins a session waits for as long.
const REACHES: Duration = Duration::from_secs(5);
/// The longest answer of the registry has some thirty megabytes, for thousands of versions.
const BYTES: u64 = 128 << 20;
const NOT_COME: &str = "The newer version did not come. Nova tries it again in an hour.";

/// What came of it when a newer program was to come.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Came {
    Newer,
    Not,
    /// Something began to work with the one that is there. Once that has ended it can come.
    Busy,
}

/// How long until it is looked again who works with a program. It can be in use all day, and each look goes through every
/// program of the computer.
pub(crate) const AGAIN: Duration = Duration::from_secs(5);

/// Who is at the program of one agent. All its accounts have the same one. Taken in this order.
#[derive(Default)]
pub(crate) struct Gate {
    /// By whoever waits until nothing works with it any more.
    waits: Mutex<()>,
    /// By whoever brings a newer one.
    renews: Mutex<()>,
    /// By each that asks it something for Nova. Whoever brings a newer one waits for the answers, however long they take, and
    /// nobody asks anew before that is over.
    pub asks: RwLock<()>,
    /// By each session that begins. It works from then on, so nobody waits for one of these.
    pub starts: RwLock<()>,
}

impl Gate {
    /// What Nova itself asked has its answers and is gone, and it asks nothing more until this is given back.
    async fn quiet(&self) -> RwLockWriteGuard<'_, ()> {
        let asks = self.asks.write().await;
        runs::gone().await;
        asks
    }
}

/// What keeps a program from being changed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum InTheWay {
    /// What these are called.
    Sessions(Vec<String>),
    /// Nobody in Nova: a terminal, say.
    Outside,
}

#[derive(Clone, Copy)]
pub struct Renews {
    pub registry: &'static str,
    pub github: &'static str,
    pub python: &'static str,
    /// One place instead of the pages of all makers, for a test.
    pub makers: Option<&'static str>,
    /// Other programs that Nova or its agents work with.
    pub tools: &'static [&'static str],
    /// How long after its start Nova looks for the first time. Whoever begins then has other things to do.
    pub first: Duration,
    /// How often it looks whether something is due.
    pub pause: Duration,
}

impl Default for Renews {
    fn default() -> Self {
        Self {
            registry: "https://registry.npmjs.org",
            github: "https://api.github.com",
            python: "https://pypi.org",
            makers: None,
            tools: &["gh"],
            first: Duration::from_secs(10 * 60),
            pause: Duration::from_secs(15 * 60),
        }
    }
}

impl Renews {
    /// One that is only tried out leaves the programs of the person alone: a debug build, or one that a walk set up.
    pub(crate) fn unless_tried(debug: bool, walk: bool) -> Option<Self> {
        (!debug && !walk).then(Self::default)
    }
}

/// As long as this is there, the windows show that a newer one of this name is on its way.
struct OnItsWay<'a>(&'a Host, &'a str);

impl<'a> OnItsWay<'a> {
    fn new(host: &'a Host, key: &'a str) -> Self {
        crate::lock(&host.renewing).insert(key.into());
        Self(host, key)
    }
}

impl Drop for OnItsWay<'_> {
    fn drop(&mut self) {
        crate::lock(&self.0.renewing).remove(self.1);
    }
}

/// What is known of one program.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    version: String,
    /// Since when it has that one. Nothing: since before Nova knew it.
    since: Option<Ms>,
    /// This one did not work here.
    bad: Option<String>,
    /// Before that nobody looks.
    next: Ms,
    /// The same for a look that only says what there is.
    asks: Ms,
    /// What was there to be had at the last look.
    newer: String,
    /// The person pressed for it. It comes as soon as it can, also where nobody wants updates by themselves.
    wanted: bool,
    /// So they hear what came of that.
    pressed: bool,
    stuck: String,
    renew: String,
    /// Its place, from before it changes until the new one is proven.
    open: Option<PathBuf>,
    /// What the one before was, for as long. A tool that is no agent only has to start.
    was: Option<Was>,
}

<<<<<<< the-base
/// What a newer one has to do as well.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Was {
    version: String,
    speaks: bool,
    offers: bool,
}

impl Was {
    fn of(put: &Put, info: &AgentInfo) -> Self {
        Self { version: put.has.clone(), speaks: info.signed_in.is_some(), offers: !info.models.is_empty() }
    }
}

/// Ends the sentence about a bad one that somebody works with, until it is gone.
const COMES_BACK: &str = "comes back as soon as nothing works with that one.";
const IS_BACK: &str = "is there again.";
/// `was`: empty when nobody knew the number of the one before.
fn not_here(version: &str, was: &str, how: &str) -> String {
    let was = if was.is_empty() { "The one before" } else { was };
    format!("Version {version} did not work here. {was} {how}")
}

const NOT_JUDGED: &str = "Nobody can say without the network whether it works.";

||||||| d0ad81d337
=======
/// What a newer one has to do as well.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Was {
    version: String,
    speaks: bool,
    offers: bool,
}

impl Was {
    fn of(put: &Put, info: &AgentInfo) -> Self {
        Self { version: put.has.clone(), speaks: info.signed_in.is_some(), offers: !info.models.is_empty() }
    }
}

/// Ends the sentence about a bad one that somebody works with, until it is gone.
const COMES_BACK: &str = "comes back as soon as nothing works with that one.";
const IS_BACK: &str = "is there again.";

>>>>>>> as-it-was
pub(crate) async fn keep(host: Arc<Host>) {
    let Some(how) = host.limits.renews else { return };
    host.mends().await;
    sleep(how.first).await;
    loop {
        host.mends().await;
        for agent in host.agents.clone() {
            // Somebody pressed for it before this engine was there, and nobody waits for that yet.
            if host.renewed(agent.name()).wanted && host.gate(agent.name()).waits.try_lock().is_ok() {
                let me = host.clone();
                host.spawn(async move { me.renews_soon(&*agent).await });
            } else {
                host.renew(&*agent, false).await;
            }
        }
        for tool in how.tools {
            if host.may_renew() {
                host.renews(tool, Path::new(tool), None, false).await;
            }
        }
        host.renews_servers().await;
        sleep(how.pause).await;
    }
}

/// What came of it, or nothing when it broke on the way: that stands in the log. What one program says or does can break one
/// look at it, and never whoever looks after all of them.
async fn whole<T>(look: impl Future<Output = T>) -> Option<T> {
    let mut look = pin!(look);
    poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| look.as_mut().poll(cx))) {
        Ok(polled) => polled.map(Some),
        Err(_) => Poll::Ready(None),
    })
    .await
}

/// Whether it starts and says this version.
async fn answers(it: &Program, version: &str) -> bool {
    let said = timeout(SAYS, it.does(&["--version"], &std::env::temp_dir(), &[])).await;
    matches!(said, Ok(Ok((said, Some(0)))) if said.contains(version))
}

/// Whether it is this very version: 1.1.1 stands in 1.1.10, too.
async fn is_at(program: &Path, version: &str) -> bool {
    let Some(it) = process::find(program).filter(|_| !version.is_empty()) else { return false };
    let said = timeout(SAYS, it.does(&["--version"], &std::env::temp_dir(), &[])).await;
    matches!(said, Ok(Ok((said, Some(0)))) if names(&said, version))
}

fn names(said: &str, version: &str) -> bool {
    let goes_on = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '_');
    said.match_indices(version).any(|(at, _)| {
        let mut after = said[at + version.len()..].chars();
        let more = match after.next() {
            Some('.') => after.next().is_some_and(goes_on),
            next => next.is_some_and(goes_on),
        };
        !more && !said[..at].ends_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))
    })
}

async fn says(program: &Path, version: &str) -> bool {
    match process::find(program) {
        Some(it) => answers(&it, version).await,
        None => false,
    }
}

/// How often the whole computer was looked through for that.
#[cfg(feature = "pretend")]
pub static LOOKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

async fn who(folder: &Path) -> Who {
    #[cfg(feature = "pretend")]
    LOOKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let folder = folder.to_owned();
    // Where nobody can say it, somebody may.
    spawn_blocking(move || runs::who(&folder)).await.unwrap_or(Who { others: true, ..Who::default() })
}

/// Whether anybody but Nova itself runs something from this folder.
async fn busy(folder: &Path) -> bool {
    who(folder).await != Who::default()
}

/// The same of the program as it is now, too: with some makers each version has a place of its own.
async fn used(key: &str, program: &Path, folder: &Path) -> bool {
    let now = Put::here(key, program).map(|it| it.folder).filter(|it| it != folder);
    busy(folder).await || matches!(&now, Some(now) if busy(now).await)
}

/// The one before is there again. What was tried of the new one is gone first: Windows moves none that runs.
async fn back(put: &Put, name: &str, keep: &Path) -> bool {
    runs::gone().await;
    put.back(name, keep).await.is_ok()
}

impl Host {
    pub(crate) fn gate(&self, agent: &str) -> Arc<Gate> {
        crate::lock(&self.gates).entry(of_account(agent).0.into()).or_default().clone()
    }

    /// Asks the program of this agent something for Nova itself. No newer one takes its place before the answer is there.
    /// `question`: its time begins when it is polled, so not before it may be asked.
    pub(crate) async fn asking<T>(&self, agent: &dyn Agent, question: impl Future<Output = T>) -> T {
        let gate = self.gate(agent.name());
        let _asks = gate.asks.read().await;
        question.await
    }

    /// What the person set in Settings.
    pub(crate) fn may_renew(self: &Arc<Self>) -> bool {
        self.write(Keep::Soon, |w| w.thing(self.nova)).is_ok_and(|it| it.is_some_and(|it| it.renews))
    }

    fn renewed(self: &Arc<Self>, agent: &str) -> Known {
        self.write(Keep::Soon, |w| w.kept(KIND, health::key(KIND, agent))).ok().flatten().unwrap_or_default()
    }

    fn knows(self: &Arc<Self>, agent: &str, change: impl FnOnce(&mut Known)) {
        let key = health::key(KIND, agent);
        let _ = self.write(Keep::Soon, |w| {
            let mut it: Known = w.kept(KIND, key)?.unwrap_or_default();
            change(&mut it);
            w.keep(KIND, key, Some(&it))
        });
    }

    /// What a program just said of itself, with what is known of its updates. Whoever changed it, the day counts.
    pub(crate) fn notes_version(self: &Arc<Self>, info: AgentInfo) -> AgentInfo {
        let Some(version) = info.version.as_ref().filter(|it| !it.is_empty() && self.limits.renews.is_some()) else {
            return info;
        };
        let mut known = self.renewed(&info.name);
        if known.version != *version {
            let since = later(version, &known.version).then(now);
            self.knows(&info.name, |it| {
                (it.version, it.since) = (version.clone(), since);
                // Somebody did it. The first time nothing was known of it yet.
                if since.is_some() {
                    (it.stuck, it.renew) = Default::default();
                }
            });
            known = self.renewed(&info.name);
        }
        let it = self.how_newer(&info.name, known, version);
        let Renewal { newer, renewing, renewed, stuck, renew, .. } = it;
        AgentInfo { newer, renewing, renewed, stuck, renew, ..info }
    }

    fn how_newer(self: &Arc<Self>, agent: &str, known: Known, version: &str) -> Renewal {
        // Where nobody wants updates none is in the way of anything.
<<<<<<< the-base
        let says = known.pressed || self.may_renew();
        let (stuck, renew) = if says { (known.stuck, known.renew) } else { Default::default() };
        Renewal {
            agent: agent.into(),
            version: version.into(),
            models: vec![],
            newer: if later(&known.newer, version) { known.newer } else { String::new() },
            renewing: crate::lock(&self.renewing).contains(agent),
            renewed: known.since,
            stuck,
            renew,
        }
    }

    /// The windows hear how it is with the program of this agent, and which models it names now.
    pub(crate) fn tells_renewal(self: &Arc<Self>, agent: &str) {
        let known = self.renewed(agent);
        let said = crate::lock(&self.versions).get(agent).cloned().unwrap_or_default();
        // A bad one says nothing of itself, and no window may go on showing that it is on its way.
        let version = if said.is_empty() { known.version.clone() } else { said };
        if version.is_empty() {
            return;
        }
        let it = self.how_newer(agent, known, &version);
        let models = crate::lock(&self.models).get(agent).cloned().unwrap_or_default();
        self.core().send(&Down::Renewal(Renewal { models, ..it }), |w| w.watches && w.guest.is_none());
    }

    /// The person wants the newer one.
    pub(crate) async fn wants_newer(self: &Arc<Self>, agent: &str) {
        let Some(agent) = self.agents.iter().find(|it| it.name() == agent).cloned() else { return };
        // What comes of it is told with the version. Asked before anybody can take up the press: its end may come at once.
        if crate::lock(&self.versions).get(agent.name()).is_none_or(String::is_empty) {
            self.look(&*agent, crate::By::Nova).await;
        }
        self.knows(agent.name(), |it| (it.next, it.asks, it.wanted, it.pressed) = (0, 0, true, true));
        self.renews_soon(&*agent).await;
    }

    /// Brings the one that somebody pressed for as soon as nothing works with the one that is there.
    async fn renews_soon(self: &Arc<Self>, agent: &dyn Agent) {
        let gate = self.gate(agent.name());
        let _one = gate.waits.lock().await;
        let again = self.limits.renews.map_or(AGAIN, |it| it.pause.min(AGAIN));
        let mut first = true;
        while self.renew(agent, false).await == Came::Busy && self.renewed(agent.name()).wanted {
            // Then somebody began in the very moment that the newer one was to take its place.
            if !std::mem::take(&mut first) {
                sleep(again).await;
            }
            // A session that only rests has let go of it when this comes back. The person hears of all others.
            while self.in_the_way(agent).await.is_some() {
                self.says_it_waits(agent.name());
                sleep(again).await;
            }
        }
    }

    /// Once, however often it is looked again.
    fn says_it_waits(self: &Arc<Self>, agent: &str) {
        let known = self.renewed(agent);
        let words = format!("Version {} comes as soon as nothing works with this one.", known.newer);
        if !known.newer.is_empty() && known.stuck != words {
            self.knows(agent, |it| (it.stuck, it.renew) = (words, String::new()));
            self.tells_renewal(agent);
        }
||||||| d0ad81d337
        let (stuck, renew) = if self.may_renew() { (known.stuck, known.renew) } else { Default::default() };
        AgentInfo { renewed: known.since, stuck, renew, ..info }
=======
        let says = known.pressed || self.may_renew();
        let (stuck, renew) = if says { (known.stuck, known.renew) } else { Default::default() };
        Renewal {
            agent: agent.into(),
            version: version.into(),
            models: vec![],
            newer: if later(&known.newer, version) { known.newer } else { String::new() },
            renewing: crate::lock(&self.renewing).contains(agent),
            renewed: known.since,
            stuck,
            renew,
            ..Renewal::default()
        }
    }

    /// The windows hear how it is with the program of this agent, and which models it names now.
    pub(crate) fn tells_renewal(self: &Arc<Self>, agent: &str) {
        let version = crate::lock(&self.versions).get(agent).cloned().unwrap_or_default();
        if version.is_empty() {
            return;
        }
        let it = self.how_newer(agent, self.renewed(agent), &version);
        let models = crate::lock(&self.models).get(agent).cloned().unwrap_or_default();
        self.core().send(&Down::Renewal(Renewal { models, ..it }), |w| w.watches && w.guest.is_none());
    }

    /// The same when only its models are others, which can be none.
    pub(crate) fn tells_models(self: &Arc<Self>, agent: &str, signed_in: Option<bool>) {
        let version = crate::lock(&self.versions).get(agent).cloned().unwrap_or_default();
        if version.is_empty() {
            return;
        }
        let it = self.how_newer(agent, self.renewed(agent), &version);
        let models = crate::lock(&self.models).get(agent).cloned().unwrap_or_default();
        let it = Renewal { models, all: true, signed_in, ..it };
        self.core().send(&Down::Renewal(it), |w| w.watches && w.guest.is_none());
    }

    /// The person wants the newer one.
    pub(crate) async fn wants_newer(self: &Arc<Self>, agent: &str) {
        let Some(agent) = self.agents.iter().find(|it| it.name() == agent).cloned() else { return };
        // What comes of it is told with the version. Asked before anybody can take up the press: its end may come at once.
        if crate::lock(&self.versions).get(agent.name()).is_none_or(String::is_empty) {
            self.look(&*agent, crate::By::Nova).await;
        }
        self.knows(agent.name(), |it| (it.next, it.asks, it.wanted, it.pressed) = (0, 0, true, true));
        self.renews_soon(&*agent).await;
    }

    /// Brings the one that somebody pressed for as soon as nothing works with the one that is there.
    async fn renews_soon(self: &Arc<Self>, agent: &dyn Agent) {
        let gate = self.gate(agent.name());
        let _one = gate.waits.lock().await;
        let again = self.limits.renews.map_or(AGAIN, |it| it.pause.min(AGAIN));
        let mut first = true;
        while self.renew(agent, false).await == Came::Busy && self.renewed(agent.name()).wanted {
            // Then somebody began in the very moment that the newer one was to take its place.
            if !std::mem::take(&mut first) {
                sleep(again).await;
            }
            // A session that only rests has let go of it when this comes back. The person hears of all others.
            while self.in_the_way(agent).await.is_some() {
                self.says_it_waits(agent.name());
                sleep(again).await;
            }
        }
    }

    /// Once, however often it is looked again.
    fn says_it_waits(self: &Arc<Self>, agent: &str) {
        let known = self.renewed(agent);
        let words = format!("Version {} comes as soon as nothing works with this one.", known.newer);
        if !known.newer.is_empty() && known.stuck != words {
            self.knows(agent, |it| (it.stuck, it.renew) = (words, String::new()));
            self.tells_renewal(agent);
        }
>>>>>>> as-it-was
    }

    /// Finish an interrupted exchange even if new updates are off. A busy folder can wait for the next look.
    async fn mends(self: &Arc<Self>) {
        let tools = self.limits.renews.iter().flat_map(|it| it.tools).map(|it| (*it, Path::new(it)));
        for (key, program) in self.agents.iter().filter_map(|it| Some((it.name(), it.program()?))).chain(tools) {
            if self.renewed(key).open.is_some() {
                whole(self.mends_one(key, program)).await;
            }
<<<<<<< the-base
        }
    }

    /// Whether somebody works with it, so that it has to wait for them.
    async fn mends_one(self: &Arc<Self>, key: &str, program: &Path) -> bool {
        let gate = self.gate(key);
        let _one = gate.renews.lock().await;
        // An exchange still at work may have finished while we waited.
        let _alone = (gate.quiet().await, gate.starts.write().await);
        let Some(_work) = self.core().working() else { return false };
        let Known { open: Some(file), was, bad, .. } = self.renewed(key) else { return false };
        let agent = self.agents.iter().find(|it| it.name() == key).cloned();
        // Nothing is moved under whoever works with it, and nothing is started beside them.
        let whose = agent.is_some() && was.is_some() && process::find(program).is_some();
        if whose && used(key, program, &file).await {
            return true;
        }
        // That was found out already, while somebody worked with it.
        let is_bad = match &bad {
            Some(bad) => is_at(program, bad).await,
            None => false,
        };
        let mut judged = None;
        let stands = match (&agent, &was) {
            _ if is_bad || !says(program, "").await => false,
            (Some(_), Some(was)) if is_at(program, &was.version).await => true,
            (Some(agent), Some(was)) => match self.weighs(&**agent, program, was, false).await {
                Some(said) => *judged.insert(said.is_ok()),
                // The next look decides.
                None => return false,
            },
            _ => true,
        };
        if !stands {
            let Some(put) = Put::again(key, &file, &self.keeps(key)) else { return false };
            if busy(&put.folder).await {
                return true;
            }
            if !back(&put, &name_of(program), &self.keeps(key)).await || !says(program, "").await {
                return false;
            }
        }
        let _ = std::fs::remove_dir_all(self.keeps(key));
        self.knows(key, |it| {
            (it.open, it.was) = (None, None);
            it.stuck = it.stuck.replace(COMES_BACK, IS_BACK);
            if let Some(good) = judged {
                let version = std::mem::take(&mut it.newer);
                it.stuck = match &was {
                    Some(was) if !good && it.pressed => not_here(&version, &was.version, IS_BACK),
                    _ => String::new(),
                };
                it.bad = if good { it.bad.take() } else { Some(version) };
                (it.wanted, it.pressed) = (false, false);
            }
        });
        crate::lock(&self.mute).remove(key);
        if let (false, Some(agent)) = (stands, agent) {
            // What is known of it is what the bad one said.
            self.asks_now(&*agent).await;
        }
        self.tells_renewal(key);
        false
    }

    /// Whether anything answers where one asks for newer versions, whatever it says.
    async fn reaches_maker(&self, agent: &str) -> bool {
        let Some(how) = self.limits.renews else { return false };
        let page = makers::news(agent, how.makers).unwrap_or_else(|| how.registry.into());
        let Some(http) = nova_mcp::client::http(&page).ok().and_then(|it| it.timeout(REACHES).build().ok()) else {
            return false;
        };
        http.get(page).header("user-agent", "Nova").send().await.is_ok()
    }

    /// The bad one goes as soon as nobody works with it. What else is in the way is not over in seconds: `keep` looks again.
    fn mends_soon(self: &Arc<Self>, key: &str, program: &Path) {
        let (me, key, program) = (self.clone(), key.to_owned(), program.to_owned());
        let again = self.limits.renews.map_or(AGAIN, |it| it.pause.min(AGAIN));
        self.spawn(async move {
            loop {
                sleep(again).await;
                if whole(me.mends_one(&key, &program)).await != Some(true) {
                    break;
                }
            }
        });
||||||| d0ad81d337
            // An exchange still at work may have finished while we waited.
            let _alone = self.swaps.write().await;
            let Some(_work) = self.core().working() else { return };
            let Some(file) = self.renewed(key).open else { continue };
            if !says(program, "").await {
                let Some(put) = Put::of(&file) else { continue };
                if busy(&put.folder).await
                    || put.back(&name_of(program), &self.keeps(key)).await.is_err()
                    || !says(program, "").await
                {
                    continue;
                }
            }
            self.knows(key, |it| it.open = None);
        }
=======
        }
>>>>>>> as-it-was
    }

    async fn mends_one(self: &Arc<Self>, key: &str, program: &Path) {
        let gate = self.gate(key);
        let _one = gate.renews.lock().await;
        // An exchange still at work may have finished while we waited.
        let _alone = (gate.quiet().await, gate.starts.write().await);
        let Some(_work) = self.core().working() else { return };
        let Known { open: Some(file), was, .. } = self.renewed(key) else { return };
        let agent = self.agents.iter().find(|it| it.name() == key).cloned();
        let starts = says(program, "").await;
        let stands = match (&agent, &was) {
            _ if !starts => false,
            // Nothing is moved under whoever works with it.
            (Some(_), Some(_)) if used(key, program, &file).await => return,
            (Some(agent), Some(was)) => {
                !was.version.is_empty() && says(program, &was.version).await || self.proves(&**agent, was).await.is_ok()
            }
            _ => true,
        };
        if !stands {
            let Some(put) = Put::again(key, &file, &self.keeps(key)) else { return };
            if busy(&put.folder).await
                || !back(&put, &name_of(program), &self.keeps(key)).await
                || !says(program, "").await
            {
                return;
            }
        }
        let _ = std::fs::remove_dir_all(self.keeps(key));
        self.knows(key, |it| {
            (it.open, it.was) = (None, None);
            it.stuck = it.stuck.replace(COMES_BACK, IS_BACK);
        });
        if let (false, Some(agent)) = (stands, agent) {
            // What is known of it is what the bad one said.
            self.asks_now(&*agent).await;
            self.tells_renewal(key);
        }
    }

    /// The bad one goes as soon as nobody works with it.
    fn mends_soon(self: &Arc<Self>, key: &str, program: &Path) {
        let (me, key, program) = (self.clone(), key.to_owned(), program.to_owned());
        let again = self.limits.renews.map_or(AGAIN, |it| it.pause.min(AGAIN));
        self.spawn(async move {
            while me.renewed(&key).open.is_some() {
                sleep(again).await;
                whole(me.mends_one(&key, &program)).await;
            }
        });
    }

    /// The program of this agent could be brought up to date with one press, where nobody wants that by itself.
    pub(crate) fn could_renew(self: &Arc<Self>, agent: &dyn Agent) -> bool {
        let put = || Put::here(agent.name(), agent.program()?);
        self.limits.renews.is_some() && !self.may_renew() && put().is_some()
    }

    /// Why a press for that changed nothing. Empty: there is nothing newer, or it did not work.
    pub(crate) fn stuck(self: &Arc<Self>, agent: &str) -> String {
        self.renewed(agent).stuck
    }

    pub(crate) async fn tries_again(self: &Arc<Self>, agent: &dyn Agent) {
        self.knows(agent.name(), |it| it.next = 0);
        self.renew(agent, false).await;
    }

    /// Brings the program of an agent up to date when it can be done now. `needed`: a model asks for it.
    pub(crate) async fn renew(self: &Arc<Self>, agent: &dyn Agent, needed: bool) -> Came {
        match agent.program() {
            Some(program) => self.renews(agent.name(), program, Some(agent), needed).await,
            None => Came::Not,
        }
    }

    /// Who works with the program of this agent, so that it cannot be changed now. Nothing of theirs is stopped. A session that
    /// only rests lets go of it, and that is waited for.
    pub(crate) async fn in_the_way(self: &Arc<Self>, agent: &dyn Agent) -> Option<InTheWay> {
        let folder = Put::here(agent.name(), agent.program()?)?.folder;
        loop {
            let Who { agents, left, others } = who(&folder).await;
            let (mut works, rests): (Vec<_>, Vec<_>) = agents.into_iter().partition(|id| self.works(ThingId(*id)));
            works.extend(left);
            if works.is_empty() && !others {
                if rests.is_empty() {
                    return None;
                }
                for id in rests {
                    if self.lets_go(ThingId(id)).await == Some(false) {
                        works.push(id);
                    }
                }
                if works.is_empty() {
                    // Another reason may have ended one of them a moment ago.
                    runs::gone().await;
                    sleep(Duration::from_millis(50)).await;
                    continue;
                }
            }
            works.sort_unstable();
            works.dedup();
            let name = |id: &Uuid| Some(self.write(Keep::Soon, |w| w.thing(ThingId(*id))).ok()??.name);
            let names: Vec<_> = works.iter().filter_map(name).collect();
            return Some(if names.is_empty() { InTheWay::Outside } else { InTheWay::Sessions(names) });
        }
    }

    fn works(self: &Arc<Self>, thing: ThingId) -> bool {
        let it = self.write(Keep::Soon, |w| w.thing(thing)).ok().flatten();
        it.is_some_and(|it| it.background.is_some() || matches!(it.mark, Mark::Working { .. } | Mark::Asks))
    }

    /// Whether this session has let go of its program, now that it was asked to. Nothing: it has none any more.
    async fn lets_go(self: &Arc<Self>, thing: ThingId) -> Option<bool> {
        let (tell, told) = oneshot::channel();
        self.order(&mut self.core(), thing, Order::Goes(tell));
        told.await.ok()
    }

    /// One look at one program, and the newer one if it can come now. What breaks in it has not come, as with any other
    /// failure.
    async fn renews(self: &Arc<Self>, key: &str, program: &Path, agent: Option<&dyn Agent>, needed: bool) -> Came {
        if let Some(came) = whole(self.takes_newer(key, program, agent, needed)).await {
            return came;
        }
        self.knows(key, |it| {
            (it.next, it.asks) = (now() + HOUR, now() + HOUR);
            if it.pressed {
                (it.stuck, it.renew) = (NOT_COME.into(), String::new());
            }
        });
        self.tells_renewal(key);
        Came::Not
    }

    async fn takes_newer(self: &Arc<Self>, key: &str, program: &Path, agent: Option<&dyn Agent>, needed: bool) -> Came {
        // Also when a person presses: this Nova is only tried out, and the programs are real.
        if self.limits.renews.is_none() {
            return Came::Not;
        }
        let had = self.renewed(key).version;
        let gate = self.gate(key);
        let _one = gate.renews.lock().await;
        let known = self.renewed(key);
        // Whoever had its turn before brought it.
        if needed && !had.is_empty() && later(&known.version, &had) {
            return Came::Newer;
        }
        let takes = needed || known.wanted || self.may_renew();
        let next = if takes { known.next } else { known.asks };
        if known.open.is_some() || !needed && next > now() || process::is_out(program) {
            return Came::Not;
        }
        let Some(mut put) = Put::here(key, program) else {
            // It came by a way that Nova does not know. That somebody changed it shows when it says another version.
            if let Some(agent) = agent {
                self.look(agent, crate::By::Passing).await;
            }
            self.knows(key, |it| {
                (it.next, it.asks) = (now() + DAY, now() + DAY);
                (it.newer, it.wanted) = Default::default();
            });
            return Came::Not;
        };
        if let (true, Some(agent)) = (put.has.is_empty(), agent) {
            put.has = self.look(agent, crate::By::Nova).await.version.unwrap_or_default();
        }
        let busy = takes && busy(&put.folder).await;
        if !takes || busy && !needed && known.asks <= now() {
            let want = self.wants(&put, known.bad.as_deref(), false, true).await;
            self.knows(key, |it| {
                it.asks = now() + if want.is_ok() { DAY } else { HOUR };
                // Where nothing is newer nobody waits for it, and no session has to let go of what it has.
                if let Ok(None) = want {
                    (it.wanted, it.pressed) = (false, false);
                }
                it.newer = want.ok().map_or_else(|| it.newer.clone(), Option::unwrap_or_default);
            });
        }
        if busy || !takes {
            self.tells_renewal(key);
            return if busy { Came::Busy } else { Came::Not };
        }
        let want = self.wants(&put, known.bad.as_deref(), needed, false).await;
        let took = match &want {
<<<<<<< the-base
            Ok(Some(want)) => {
                let _on_its_way = OnItsWay::new(self, key);
                self.knows(key, |it| it.newer.clone_from(want));
                self.tells_renewal(key);
                let took = self.brings((key, program, agent), &put, want).await;
                // What is known of it is what the bad one said, or did not say. One that is still there is not started again.
                if let (Took::Bad(_), Some(agent), None) = (&took, agent, self.renewed(key).open) {
                    self.asks_now(agent).await;
                }
                took
            }
||||||| d0ad81d337
            Ok(Some(want)) => self.brings((key, program, agent), &put, want, needed).await,
=======
            Ok(Some(want)) => {
                let _on_its_way = OnItsWay::new(self, key);
                self.knows(key, |it| it.newer.clone_from(want));
                self.tells_renewal(key);
                let took = self.brings((key, program, agent), &put, want).await;
                // What is known of it is what the bad one said, or did not say.
                if let (Took::Bad(_), Some(agent)) = (&took, agent) {
                    self.asks_now(agent).await;
                }
                took
            }
>>>>>>> as-it-was
            Ok(None) => Took::New,
            Err(why) => Took::Failed(why.clone()),
        };
        let knows = want.is_ok();
        let want = want.ok().flatten().unwrap_or_default();
        let wait = match took {
            Took::Busy => 0,
            Took::Failed(_) | Took::NoRoom => HOUR,
            _ => DAY,
        };
        let (stuck, renew) = match &took {
            Took::NoRights => (format!("Version {want} needs an administrator."), put.command(&want)),
            Took::NoRoom => (format!("There is no room on the disk for version {want}."), String::new()),
<<<<<<< the-base
            Took::Bad(_) if known.pressed => {
                let how = if self.renewed(key).open.is_some() { COMES_BACK } else { IS_BACK };
                (not_here(&want, &put.has, how), String::new())
            }
            Took::Failed(why) if known.pressed && why == NOT_JUDGED => {
                (format!("Version {want} is there. Nova tries it once its maker can be reached."), String::new())
            }
            Took::Failed(_) if known.pressed => (NOT_COME.into(), String::new()),
||||||| d0ad81d337
=======
            Took::Bad(_) if known.pressed => {
                let how = if self.renewed(key).open.is_some() { COMES_BACK } else { IS_BACK };
                (format!("Version {want} did not work here. {} {how}", put.has), String::new())
            }
            Took::Failed(_) if known.pressed => (NOT_COME.into(), String::new()),
>>>>>>> as-it-was
            _ => Default::default(),
        };
        self.knows(key, |it| {
            (it.next, it.asks) = (now() + wait, now() + wait.max(HOUR));
            // What could not even be tried says nothing about what is in the way.
            if known.pressed || !matches!(took, Took::Busy | Took::Failed(_)) {
                (it.stuck, it.renew) = (stuck, renew);
            }
            if let Took::Bad(_) = took {
                it.bad = Some(want.clone());
            }
            if knows {
                let still = matches!(took, Took::Busy | Took::Failed(_) | Took::NoRights | Took::NoRoom);
                it.newer = if still { want.clone() } else { String::new() };
            }
            it.wanted &= matches!(took, Took::Busy | Took::Failed(_));
            it.pressed &= took != Took::New;
        });
        let came = match took {
            Took::New if !want.is_empty() => Came::Newer,
            Took::Busy => Came::Busy,
            _ => Came::Not,
        };
        if came == Came::Newer {
            // What it said of itself is about the one before.
            crate::lock(&self.lately).remove(key);
            crate::lock(&self.mute).remove(key);
            self.core().windows.values_mut().for_each(|w| w.look = None);
        }
        self.tells_renewal(key);
        came
    }

    /// Where a package manager throws away the one before, it is kept here for as long.
    fn keeps(&self, key: &str) -> PathBuf {
        self.folder.join("before").join(key)
    }

    async fn brings(
        self: &Arc<Self>,
        (key, program, agent): (&str, &Path, Option<&dyn Agent>),
        put: &Put,
        want: &str,
    ) -> Took {
        let room = health::free(&put.folder).map_or(health::ROOM, |it| it as f64 / health::GIGA);
        if room < health::ROOM {
            return Took::NoRoom;
        }
        let (name, keep) = (name_of(program), self.keeps(key));
        if let (true, Some(agent)) = (put.at_once(), agent) {
            return self.brings_itself((key, program, agent), put, want).await;
        }
        let made = put.fetches(&name, want).await;
        if made != Took::New {
            return made;
        }
        let before = match agent {
            Some(agent) => self.asks_now(agent).await,
            None => AgentInfo::default(),
        };
        let gate = self.gate(key);
        let _asks = gate.quiet().await;
        // Whoever starts an agent now waits a moment. Nobody waits for one that is just starting.
        let Ok(_starts) = gate.starts.try_write() else { return Took::Busy };
        let Some(_work) = self.core().working() else { return Took::Busy };
        if self.renewed(key).open.is_some() || busy(&put.folder).await {
            return Took::Busy;
        }
        let was = agent.map(|_| Was::of(put, &before));
        self.knows(key, |known| (known.open, known.was) = (Some(put.file.clone()), was.clone()));
        let mut took = put.swaps(want, &keep).await;
        if took == Took::New && !says(program, want).await {
            took = Took::Bad("It does not start in its place.".into());
        }
<<<<<<< the-base
        if let (Took::New, Some(agent), Some(was)) = (&took, agent, &was) {
            took = match self.weighs(agent, program, was, true).await {
                Some(Ok(version)) => {
                    self.knows(key, |it| (it.version, it.since) = (version, Some(now())));
                    took
                }
                Some(Err(why)) => why,
                // `keep` decides later, and until then the way back stays.
                None => return Took::Failed(NOT_JUDGED.into()),
            };
||||||| d0ad81d337
        if let (Took::New, Some(agent)) = (&took, agent) {
            // It says its version. Whether it still speaks as this agent does is another thing.
            let info = self.asks_itself(agent, crate::By::Update).await;
            let speaks = info.signed_in.is_some() || before.signed_in.is_none();
            let offers = !info.models.is_empty() || before.models.is_empty();
            match info.version.filter(|it| !it.is_empty() && speaks && offers) {
                Some(version) => self.knows(key, |it| (it.version, it.since) = (version, Some(now()))),
                None => took = Took::Bad("It does not answer as this agent does.".into()),
            }
=======
        if let (Took::New, Some(agent), Some(was)) = (&took, agent, &was) {
            took = match self.proves(agent, was).await {
                Ok(version) => {
                    self.knows(key, |it| (it.version, it.since) = (version, Some(now())));
                    took
                }
                Err(why) => why,
            };
>>>>>>> as-it-was
        }
        let stands = match took {
            Took::New | Took::Busy => true,
            Took::Bad(_) => false,
            // A package manager that failed may have done half of it.
            _ => says(program, &put.has).await,
        };
        if stands || back(put, &name, &keep).await {
            if took == Took::New {
                put.proven();
            }
            let _ = std::fs::remove_dir_all(keep);
            self.knows(key, |known| (known.open, known.was) = (None, None));
        }
        took
    }

<<<<<<< the-base
    /// What it says of itself now. One that breaks whoever reads it has said nothing.
    async fn asks_now(self: &Arc<Self>, agent: &dyn Agent) -> AgentInfo {
        whole(self.asks_itself(agent, crate::By::Update)).await.unwrap_or_default()
    }

    /// It says its version. Whether it still speaks as this agent does is another thing.
    async fn proves(self: &Arc<Self>, agent: &dyn Agent, was: &Was) -> Result<String, Took> {
        let info = self.asks_now(agent).await;
        let speaks = info.signed_in.is_some() || !was.speaks;
        let offers = !info.models.is_empty() || !was.offers;
        let version = info.version.filter(|it| !it.is_empty() && speaks && offers);
        version.ok_or_else(|| Took::Bad("It does not answer as this agent does.".into()))
    }

    /// The same for one that starts. Nothing: what it does not say can need the network, and that was not there all the time.
    /// `came`: just now, over the network.
    async fn weighs(
        self: &Arc<Self>,
        agent: &dyn Agent,
        program: &Path,
        was: &Was,
        came: bool,
    ) -> Option<Result<String, Took>> {
        let there = came || self.reaches_maker(agent.name()).await;
        // Else what the one before said is taken for its own, once it said nothing in a talk.
        crate::lock(&self.mute).remove(agent.name());
        let said = self.proves(agent, was).await;
        let counts = said.is_ok() || there && self.reaches_maker(agent.name()).await || !says(program, "").await;
        counts.then_some(said)
    }

    /// The program changes itself, which takes as long as its download. Whoever starts it meanwhile gets the one or the
    /// other, as with its maker's own updates, and nobody waits.
    async fn brings_itself(
        self: &Arc<Self>,
        (key, program, agent): (&str, &Path, &dyn Agent),
        put: &Put,
        want: &str,
    ) -> Took {
        let (keep, gate) = (self.keeps(key), self.gate(key));
        let was = Was::of(put, &self.asks_now(agent).await);
        {
            let _asks = gate.quiet().await;
            let Ok(_starts) = gate.starts.try_write() else { return Took::Busy };
            if busy(&put.folder).await {
                return Took::Busy;
            }
            if let Err(why) = put.notes(&keep).await {
                return Took::Failed(why);
            }
            self.knows(key, |known| (known.open, known.was) = (Some(put.file.clone()), Some(was.clone())));
        }
        let mut took = put.fetches(&name_of(program), want).await;
        let _alone = (gate.quiet().await, gate.starts.write().await);
        let Some(_work) = self.core().working() else { return Took::Busy };
        if took == Took::New {
            took = match self.weighs(agent, program, &was, true).await {
                None => return Took::Failed(NOT_JUDGED.into()),
                Some(said) => match said {
                    // It can say that all is well and do nothing.
                    Ok(version) if version == put.has => Took::Failed("It brought nothing.".into()),
                    Ok(version) => {
                        self.knows(key, |it| (it.version, it.since) = (version, Some(now())));
                        took
                    }
                    Err(why) => why,
                },
            };
        }
        let stands = match took {
            Took::New => true,
            Took::Bad(_) => false,
            _ => says(program, "").await,
        };
        // Whoever began meanwhile may work with the new one. What was tried of it just now is nobody.
        if let Took::Bad(_) = took {
            runs::gone().await;
            if used(key, program, &put.folder).await {
                self.mends_soon(key, program);
                return took;
            }
        }
        if stands || back(put, &name_of(program), &keep).await {
            let _ = std::fs::remove_dir_all(keep);
            self.knows(key, |known| (known.open, known.was) = (None, None));
        }
        took
    }

    /// `only`: nothing is taken now.
    async fn wants(&self, put: &Put, bad: Option<&str>, needed: bool, only: bool) -> Result<Option<String>, String> {
||||||| d0ad81d337
    async fn wants(&self, put: &Put, bad: Option<&str>, needed: bool) -> Result<Option<String>, String> {
=======
    /// What it says of itself now. One that breaks whoever reads it has said nothing.
    async fn asks_now(self: &Arc<Self>, agent: &dyn Agent) -> AgentInfo {
        whole(self.asks_itself(agent, crate::By::Update)).await.unwrap_or_default()
    }

    /// It says its version. Whether it still speaks as this agent does is another thing.
    async fn proves(self: &Arc<Self>, agent: &dyn Agent, was: &Was) -> Result<String, Took> {
        let info = self.asks_now(agent).await;
        let speaks = info.signed_in.is_some() || !was.speaks;
        let offers = !info.models.is_empty() || !was.offers;
        let version = info.version.filter(|it| !it.is_empty() && speaks && offers);
        version.ok_or_else(|| Took::Bad("It does not answer as this agent does.".into()))
    }

    /// The program changes itself, which takes as long as its download. Whoever starts it meanwhile gets the one or the
    /// other, as with its maker's own updates, and nobody waits.
    async fn brings_itself(
        self: &Arc<Self>,
        (key, program, agent): (&str, &Path, &dyn Agent),
        put: &Put,
        want: &str,
    ) -> Took {
        let (keep, gate) = (self.keeps(key), self.gate(key));
        let was = Was::of(put, &self.asks_now(agent).await);
        {
            let _asks = gate.quiet().await;
            let Ok(_starts) = gate.starts.try_write() else { return Took::Busy };
            if busy(&put.folder).await {
                return Took::Busy;
            }
            if let Err(why) = put.notes(&keep).await {
                return Took::Failed(why);
            }
            self.knows(key, |known| (known.open, known.was) = (Some(put.file.clone()), Some(was.clone())));
        }
        let mut took = put.fetches(&name_of(program), want).await;
        let _alone = (gate.quiet().await, gate.starts.write().await);
        let Some(_work) = self.core().working() else { return Took::Busy };
        if took == Took::New {
            took = match self.proves(agent, &was).await {
                // It can say that all is well and do nothing.
                Ok(version) if version == put.has => Took::Failed("It brought nothing.".into()),
                Ok(version) => {
                    self.knows(key, |it| (it.version, it.since) = (version, Some(now())));
                    took
                }
                Err(why) => why,
            };
        }
        let stands = match took {
            Took::New => true,
            Took::Bad(_) => false,
            _ => says(program, "").await,
        };
        // Whoever began meanwhile may work with the new one. What was tried of it just now is nobody.
        if let Took::Bad(_) = took {
            runs::gone().await;
            if used(key, program, &put.folder).await {
                self.mends_soon(key, program);
                return took;
            }
        }
        if stands || back(put, &name_of(program), &keep).await {
            let _ = std::fs::remove_dir_all(keep);
            self.knows(key, |known| (known.open, known.was) = (None, None));
        }
        took
    }

    /// `only`: nothing is taken now.
    async fn wants(&self, put: &Put, bad: Option<&str>, needed: bool, only: bool) -> Result<Option<String>, String> {
>>>>>>> as-it-was
        let Some(source) = put.says() else { return Ok(None) };
        self.newest(source, put.offers(only).await?, &put.has, bad, needed).await
    }

    /// The version to take instead of the one it has, when there is one. `only`: no other can be had. Only the name of the
    /// package goes out.
    async fn newest(
        &self,
        source: Says<'_>,
        only: Option<String>,
        has: &str,
        bad: Option<&str>,
        needed: bool,
    ) -> Result<Option<String>, String> {
        let Some(how) = self.limits.renews.filter(|_| only.as_ref().is_none_or(|it| later(it, has))) else {
            return Ok(None);
        };
        let words = |it: &Value| it.as_str().unwrap_or_default().to_owned();
        let (offers, all) = match source {
            // Its maker lets it out step by step, and does not say since when it is there.
            Says::Maker(agent) => {
                let offers = match (only, makers::news(agent, how.makers)) {
                    (Some(it), _) => it,
                    (None, Some(page)) => {
                        makers::version(agent, &asked(&page).await?).ok_or("Its maker's page says no version.")?
                    }
                    (None, None) => return Ok(None),
                };
                return Ok(Some(offers).filter(|it| later(it, has) && bad != Some(it)));
            }
            Says::Npm(name) => {
                let name = name.replace('/', "%2f");
                let offers = match &only {
                    Some(it) => it.clone(),
                    None => words(&read(&format!("{}/-/package/{name}/dist-tags", how.registry)).await?["latest"]),
                };
                // That list is tiny, and mostly nothing is new.
                if !later(&offers, has) {
                    return Ok(None);
                }
                let all = asked(&format!("{}/{name}", how.registry)).await?;
                (offers, spawn_blocking(move || of_npm(&all)).await.map_err(|e| e.to_string())??)
            }
            Says::Python(name) => {
                let said = read(&format!("{}/pypi/{name}/json", how.python)).await?;
                let one = |(version, files): (&String, &Value)| {
                    let files = files.as_array()?;
                    let at = files.iter().filter_map(|it| when(it["upload_time_iso_8601"].as_str()?)).max();
                    Some(Release {
                        version: version.clone(),
                        at,
                        withdrawn: files.iter().any(|it| it["yanked"] == true),
                    })
                };
                (
                    words(&said["info"]["version"]),
                    said["releases"].as_object().into_iter().flatten().filter_map(one).collect(),
                )
            }
            Says::GitHub(repo) => {
                let version = only.clone().unwrap_or_default();
                let said = read(&format!("{}/repos/{repo}/releases/tags/v{version}", how.github)).await?;
                let at = said["published_at"].as_str().and_then(when);
                (version.clone(), vec![Release { version, at, withdrawn: said["prerelease"] == true }])
            }
        };
        let took = pick(&all, &offers, has, bad, now(), needed);
        Ok(took.filter(|it| only.is_none() || *it == offers).map(Into::into))
    }
}

fn name_of(program: &Path) -> String {
    program.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

async fn read(url: &str) -> Result<Value, String> {
    serde_json::from_reader(unzipped(&asked(url).await?)).map_err(|e| e.to_string())
}

pub(crate) async fn asked(url: &str) -> Result<Vec<u8>, String> {
    let words = |why: reqwest::Error| why.without_url().to_string();
    let http =
        nova_mcp::client::http(url)?.user_agent("Nova").timeout(Duration::from_secs(120)).build().map_err(words)?;
    let call = http.get(url).header("accept-encoding", "gzip");
    let came = call.send().await.and_then(|it| it.error_for_status()).map_err(words)?;
    came.bytes().await.map(Into::into).map_err(words)
}

/// What is needed of a package, without ever holding the rest.
#[derive(Deserialize)]
struct Doc {
    time: HashMap<String, String>,
    versions: HashMap<String, One>,
}

#[derive(Deserialize)]
struct One {
    /// Why nobody should use it. A few registries say `false`.
    #[serde(default)]
    deprecated: Value,
}

fn when(words: &str) -> Option<Ms> {
    Some(chrono::DateTime::parse_from_rfc3339(words).ok()?.timestamp_millis())
}

/// A registry may leave it as it is.
pub(crate) fn unzipped(said: &[u8]) -> Box<dyn Read + '_> {
    nova_mcp::client::unzipped(said, BYTES)
}

fn of_npm(said: &[u8]) -> Result<Vec<Release>, String> {
    let doc: Doc = serde_json::from_reader(BufReader::new(unzipped(said))).map_err(|e| e.to_string())?;
    let one = |(version, it): (&String, &One)| Release {
        version: version.clone(),
        at: doc.time.get(version).and_then(|it| when(it)),
        withdrawn: !matches!(&it.deprecated, Value::Null | Value::Bool(false)) && it.deprecated != "",
    };
    Ok(doc.versions.iter().map(one).collect())
}

#[cfg(test)]
#[test]
fn the_one_before_is_named_also_where_nobody_knew_its_number() {
    assert_eq!(not_here("1.1.0", "1.0.0", IS_BACK), "Version 1.1.0 did not work here. 1.0.0 is there again.");
    assert_eq!(not_here("1.1.0", "", IS_BACK), "Version 1.1.0 did not work here. The one before is there again.");
}

#[cfg(test)]
#[test]
fn a_version_is_named_whole_or_not_at_all() {
    for said in ["made 1.1.1", "v1.1.1\n", "1.1.1 (Made)", "made/1.1.1, from today", "It is 1.1.1."] {
        assert!(names(said, "1.1.1"), "{said}");
    }
    for said in ["made 1.1.10", "1.1.1-beta.2", "1.1.1.4", "11.1.1", "2.1.1.1", "1.1.1+4", ""] {
        assert!(!names(said, "1.1.1"), "{said}");
    }
}

#[cfg(test)]
#[test]
fn one_that_is_only_tried_out_updates_nothing() {
    for (debug, walk) in [(true, false), (false, true), (true, true)] {
        assert!(Renews::unless_tried(debug, walk).is_none(), "a debug build: {debug}, set up by a walk: {walk}");
    }
    assert!(Renews::unless_tried(false, false).is_some());
}
