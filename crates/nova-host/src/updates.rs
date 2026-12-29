//! Keeps the programs of the agents up to date, so that nobody has to think of it. Once a day it looks what there is, and
//! takes it while nothing of that program runs. How one is changed without ever being half there: `nova_agents::updates`.
//!
//! Only what an installer put there that Nova can use beside the old one is changed. A program whose maker updates it does
//! that itself, and here it is only seen that it did.

mod launched;
mod managers;

use crate::{Host, health, turn::Order};
use managers::{Put, Says};
use nova_agents::{
    Agent,
    process::{self, Program},
    runs,
    updates::{Release, Took, later, pick},
};
use nova_model::{AgentInfo, Mark, Ms, ThingId};
use nova_store::{Keep, now};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{BufReader, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    task::spawn_blocking,
    time::{Instant, sleep, timeout},
};

const KIND: &str = "renewed";
const HOUR: Ms = 3_600_000;
const DAY: Ms = 24 * HOUR;
/// For a program to say its version. The first time whatever looks for viruses reads all of it.
const SAYS: Duration = Duration::from_secs(60);
/// The longest answer of the registry has some thirty megabytes, for thousands of versions.
const BYTES: u64 = 128 << 20;

/// So long a program that was told to end has for it.
const ENDS: Duration = Duration::from_secs(10);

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
    stuck: String,
    renew: String,
    /// Its place, from before it changes until the new one is proven.
    open: Option<PathBuf>,
}

pub(crate) async fn keep(host: Arc<Host>) {
    let Some(how) = host.limits.renews else { return };
    host.mends().await;
    sleep(how.first).await;
    loop {
        host.mends().await;
        for agent in host.agents.clone() {
            if host.may_renew() {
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

/// Whether it starts and says this version.
async fn answers(it: &Program, version: &str) -> bool {
    let said = timeout(SAYS, it.does(&["--version"], &std::env::temp_dir(), &[])).await;
    matches!(said, Ok(Ok((said, Some(0)))) if said.contains(version))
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

/// Whether something runs from this folder, whoever started it.
async fn busy(folder: &Path) -> bool {
    #[cfg(feature = "pretend")]
    LOOKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let folder = folder.to_owned();
    spawn_blocking(move || runs::uses(&folder)).await.unwrap_or(true)
}

impl Host {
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
        // Where nobody wants updates none is in the way of anything.
        let (stuck, renew) = if self.may_renew() { (known.stuck, known.renew) } else { Default::default() };
        AgentInfo { renewed: known.since, stuck, renew, ..info }
    }

    /// Finish an interrupted exchange even if new updates are off. A busy folder can wait for the next look.
    async fn mends(self: &Arc<Self>) {
        let tools = self.limits.renews.iter().flat_map(|it| it.tools).map(|it| (*it, Path::new(it)));
        for (key, program) in self.agents.iter().filter_map(|it| Some((it.name(), it.program()?))).chain(tools) {
            if self.renewed(key).open.is_none() {
                continue;
            }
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
    }

    /// The program of this agent could be brought up to date with one press, where nobody wants that by itself.
    pub(crate) fn could_renew(self: &Arc<Self>, agent: &dyn Agent) -> bool {
        let put = || Put::of(&process::find(agent.program()?)?.file()?);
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

    /// Brings the program of an agent up to date when it can be done now. `needed`: a model asks for it. True: it is a newer
    /// one than before.
    pub(crate) async fn renew(self: &Arc<Self>, agent: &dyn Agent, needed: bool) -> bool {
        match agent.program() {
            Some(program) => self.renews(agent.name(), program, Some(agent), needed).await,
            None => false,
        }
    }

    /// Who else works with the program of this agent, so that it cannot be changed now. Nothing of theirs is stopped. What
    /// only rests lets its program go, and this session's own has a moment to end.
    /// `known`: what was in the way a while ago. Then it looks only once.
    pub(crate) async fn in_the_way(
        self: &Arc<Self>,
        agent: &dyn Agent,
        own: ThingId,
        known: Option<&InTheWay>,
    ) -> Option<InTheWay> {
        let folder = Put::of(&process::find(agent.program()?)?.file()?)?.folder;
        let until = Instant::now() + ENDS;
        while busy(&folder).await {
            let place = folder.clone();
            let sessions = spawn_blocking(move || runs::sessions_of(&place)).await.unwrap_or_default();
            let ours = !sessions.is_empty();
            let mut works = vec![];
            for id in sessions.into_iter().map(ThingId).filter(|id| *id != own) {
                let Ok(Some(it)) = self.write(Keep::Soon, |w| w.thing(id)) else { continue };
                if it.background.is_some() || matches!(it.mark, Mark::Working { .. } | Mark::Asks) {
                    works.push(it.name);
                } else {
                    let mut core = self.core();
                    self.order(&mut core, id, Order::Disallow);
                }
            }
            if !works.is_empty() {
                return Some(InTheWay::Sessions(works));
            }
            // One of ours that only rests is about to end.
            if let Some(known) = known.filter(|_| ours) {
                return Some(known.clone());
            }
            if known.is_some() || Instant::now() > until {
                return Some(InTheWay::Outside);
            }
            sleep(Duration::from_millis(200)).await;
        }
        None
    }

    async fn renews(self: &Arc<Self>, key: &str, program: &Path, agent: Option<&dyn Agent>, needed: bool) -> bool {
        let known = self.renewed(key);
        if known.open.is_some() || !needed && known.next > now() || process::is_out(program) {
            return false;
        }
        let Some(put) = process::find(program).and_then(|it| Put::of(&it.file()?)) else {
            // Its maker sees to it. That it did shows when it says another version.
            if let Some(agent) = agent {
                self.look(agent, crate::By::Passing).await;
            }
            self.knows(key, |it| it.next = now() + DAY);
            return false;
        };
        // Its own look at this program is no work that somebody does with it.
        let looks = self.no_look(needed).await;
        if busy(&put.folder).await {
            return false;
        }
        drop(looks);
        let want = self.wants(&put, known.bad.as_deref(), needed).await;
        let took = match &want {
            Ok(Some(want)) => self.brings((key, program, agent), &put, want, needed).await,
            Ok(None) => Took::New,
            Err(why) => Took::Failed(why.clone()),
        };
        let want = want.ok().flatten().unwrap_or_default();
        let wait = match took {
            Took::Busy => 0,
            Took::Failed(_) | Took::NoRoom => HOUR,
            _ => DAY,
        };
        let (stuck, renew) = match took {
            Took::NoRights => (format!("Version {want} needs an administrator."), put.command(&want)),
            Took::NoRoom => (format!("There is no room on the disk for version {want}."), String::new()),
            _ => Default::default(),
        };
        self.knows(key, |it| {
            it.next = now() + wait;
            // What could not even be tried says nothing about what is in the way.
            if !matches!(took, Took::Busy | Took::Failed(_)) {
                (it.stuck, it.renew) = (stuck, renew);
            }
            if let Took::Bad(_) = took {
                it.bad = Some(want.clone());
            }
        });
        took == Took::New && !want.is_empty()
    }

    /// Where a package manager throws away the one before, it is kept here for as long.
    fn keeps(&self, key: &str) -> PathBuf {
        self.folder.join("before").join(key)
    }

    /// Somebody waits for the newer one: what only looks comes to its end first, and none begins.
    async fn no_look(&self, needed: bool) -> Option<tokio::sync::RwLockWriteGuard<'_, ()>> {
        if needed { Some(self.looks.write().await) } else { None }
    }

    async fn brings(
        self: &Arc<Self>,
        (key, program, agent): (&str, &Path, Option<&dyn Agent>),
        put: &Put,
        want: &str,
        needed: bool,
    ) -> Took {
        let room = health::free(&put.folder).map_or(health::ROOM, |it| it as f64 / health::GIGA);
        if room < health::ROOM {
            return Took::NoRoom;
        }
        let (name, keep) = (name_of(program), self.keeps(key));
        let made = put.fetches(&name, want).await;
        if made != Took::New {
            return made;
        }
        let before = match agent {
            Some(agent) => self.asks_itself(agent, crate::By::Update).await,
            None => AgentInfo::default(),
        };
        let _looks = self.no_look(needed).await;
        // Whoever starts an agent now waits a moment. Nobody waits for one that is just starting.
        let Ok(_alone) = self.swaps.try_write() else { return Took::Busy };
        let Some(_work) = self.core().working() else { return Took::Busy };
        if self.renewed(key).open.is_some() || busy(&put.folder).await {
            return Took::Busy;
        }
        self.knows(key, |known| known.open = Some(put.file.clone()));
        let mut took = put.swaps(want, &keep).await;
        if took == Took::New && !says(program, want).await {
            took = Took::Bad("It does not start in its place.".into());
        }
        if let (Took::New, Some(agent)) = (&took, agent) {
            // It says its version. Whether it still speaks as this agent does is another thing.
            let info = self.asks_itself(agent, crate::By::Update).await;
            let speaks = info.signed_in.is_some() || before.signed_in.is_none();
            let offers = !info.models.is_empty() || before.models.is_empty();
            match info.version.filter(|it| !it.is_empty() && speaks && offers) {
                Some(version) => self.knows(key, |it| (it.version, it.since) = (version, Some(now()))),
                None => took = Took::Bad("It does not answer as this agent does.".into()),
            }
        }
        let stands = match took {
            Took::New | Took::Busy => true,
            Took::Bad(_) => false,
            // A package manager that failed may have done half of it.
            _ => says(program, &put.has).await,
        };
        if stands || put.back(&name, &keep).await.is_ok() {
            if took == Took::New {
                put.proven();
            }
            let _ = std::fs::remove_dir_all(keep);
            self.knows(key, |known| known.open = None);
        }
        took
    }

    async fn wants(&self, put: &Put, bad: Option<&str>, needed: bool) -> Result<Option<String>, String> {
        let Some(source) = put.says() else { return Ok(None) };
        self.newest(source, put.offers().await?, &put.has, bad, needed).await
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
    if said.starts_with(&[0x1f, 0x8b]) {
        Box::new(BufReader::new(flate2::read::GzDecoder::new(said).take(BYTES)))
    } else {
        Box::new(said)
    }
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
fn one_that_is_only_tried_out_updates_nothing() {
    for (debug, walk) in [(true, false), (false, true), (true, true)] {
        assert!(Renews::unless_tried(debug, walk).is_none(), "a debug build: {debug}, set up by a walk: {walk}");
    }
    assert!(Renews::unless_tried(false, false).is_some());
}
