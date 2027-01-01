//! Asks each part of what Nova is connected to, for real, and says what came back. The window asks, and Nova itself with
//! the tool `check`.
//!
//! **Nothing is cut off in the middle.** When the time is up the answer is that none came, and the program that was asked
//! goes on to its own end: one that is just renewing its sign-in would lose it.

use crate::{
    By, Core, Host,
    decisions::clean,
    routines, servers, signed,
    tools::{plain, refuse},
};
use nova_agents::{Agent, process};
use nova_link::Way;
use nova_model::{
    ActId, AgentMay, Down, JustHere, Kind, Ms, NoCode, Rights, ServerId, ThingId, agent_may,
    health::{Device, Health, Is, Pace, Part, Span, Theirs, Used, Who, Whose},
    of_account,
    servers::{DoServer, Works},
};
use nova_store::{Keep, Result, Write, now};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::oneshot,
    task::{JoinSet, spawn_blocking},
    time::{Instant, timeout},
};
use uuid::Uuid;

/// Under these names the store keeps a program that the person chose, and what is known of a device.
const PROGRAM: &str = "program";
/// The one that was shown for an agent that was taken out since.
const BEFORE: &str = "program before";
/// The person wants it, though Nova would not begin with it by itself.
const ADDED: &str = "added";
const DEVICE: &str = "device";
const RIGHTS: &str = "rights";
/// When that was chosen, by the device where it was.
const CHOSEN: &str = "chosen";
const HERE: &str = "rights-here";
/// The agents that differ, all of them in one row.
const DIFFERS: &str = "rights-of-agents";
/// So much the clock of a device may be behind and what is chosen there now still counts.
const SLOW: Ms = 5 * 60_000;
pub const GIGA: f64 = (1u64 << 30) as f64;
/// With less room than this agents and the store begin to fail.
pub const ROOM: f64 = 1.0;
/// What a device says does not go to the disk each time.
const NOTED: i64 = 60_000;

/// What was seen, before it is a `Health`.
pub struct Seen {
    pub is: Is,
    pub words: String,
    pub version: String,
}

impl Seen {
    pub fn new(is: Is, words: impl Into<String>) -> Self {
        Self { is, words: words.into(), version: String::new() }
    }
}

pub fn key(kind: &str, name: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("nova {kind} {name}").as_bytes())
}

/// What the person lets every agent on this computer do.
pub fn rights(w: &Write) -> Result<Rights> {
    Ok(w.kept(RIGHTS, Uuid::nil())?.unwrap_or_default())
}

/// Whether what an agent may do can depend on what is kept of this kind.
pub fn is_of_rights(kind: &str) -> bool {
    [RIGHTS, HERE, DIFFERS].contains(&kind)
}

/// What counts for this agent in a session without a choice of its own.
fn usual(w: &Write, agent: &str) -> Result<Rights> {
    let all = w.kept::<Vec<AgentMay>>(DIFFERS, Uuid::nil())?.unwrap_or_default();
    Ok(agent_may(&all, agent, rights(w)?))
}

/// The one that works in it, else the one that does with its next words.
fn agent_of(w: &Write, thing: ThingId) -> Result<Option<String>> {
    if let Some(turn) = w.turn(thing)? {
        return Ok(Some(turn.agent));
    }
    Ok(w.thing(thing)?.and_then(|it| if let Kind::Thread { pick } = it.kind { pick } else { None }).map(|it| it.agent))
}

fn usual_of(w: &Write, thing: ThingId) -> Result<Rights> {
    agent_of(w, thing)?.map_or_else(|| rights(w), |agent| usual(w, &agent))
}

/// What its agent may do: what the person chose for this session alone, else for this agent, else as on this computer. A
/// helper never may more than the session that it works for.
pub fn rights_of(w: &Write, thing: ThingId) -> Result<Rights> {
    rights_with(w, thing, None)
}

/// The same for the agent that is about to work in it.
pub fn rights_with(w: &Write, thing: ThingId, agent: Option<&str>) -> Result<Rights> {
    let (mut at, mut agent, mut counts) = (Some(thing), agent, Rights::All);
    for _ in 0..8 {
        let Some(id) = at else { return Ok(counts) };
        let usual = agent.take().map_or_else(|| usual_of(w, id), |agent| usual(w, agent))?;
        counts = counts.max(w.kept::<JustHere>(HERE, id.0)?.map_or(usual, |it| it.counts(usual)));
        counts = counts.max(crate::tools::afar::rights(w, id)?);
        at = w.thing(id)?.and_then(|it| it.from);
    }
    Ok(counts.max(rights(w)?))
}

/// Nothing: as the others on this computer.
pub fn let_agent(w: &mut Write, nova: ThingId, agent: &str, rights: Option<Rights>) -> Result<()> {
    let agent = nova_model::of_account(agent).0;
    let over = self::rights(w)?;
    let mut all = w.kept::<Vec<AgentMay>>(DIFFERS, Uuid::nil())?.unwrap_or_default();
    all.retain(|it| it.agent != agent);
    all.extend(rights.map(|rights| AgentMay { agent: agent.into(), may: JustHere { rights, over } }));
    w.keep(DIFFERS, Uuid::nil(), Some(&all))?;
    w.change_thing(nova, |it| it.differs = all)
}

/// The place of this choice among those that came late.
pub fn about_agent(agent: &str) -> ThingId {
    ThingId(key(DIFFERS, nova_model::of_account(agent).0))
}

/// An older version that wrote the row of Nova since then did not know this, and left it out.
pub fn shows_differs(w: &mut Write, nova: ThingId) -> Result<()> {
    let all = w.kept::<Vec<AgentMay>>(DIFFERS, Uuid::nil())?.unwrap_or_default();
    if w.thing(nova)?.is_some_and(|it| it.differs != all) {
        w.change_thing(nova, |it| it.differs = all)
    } else {
        Ok(())
    }
}

/// What was chosen for this session alone, whatever counts now.
pub fn here(w: &Write, thing: ThingId) -> Result<Option<Rights>> {
    Ok(w.kept::<JustHere>(HERE, thing.0)?.map(|it| it.rights))
}

pub fn let_here(w: &mut Write, thing: ThingId, rights: Option<Rights>) -> Result<()> {
    let over = usual_of(w, thing)?;
    let here = rights.map(|rights| JustHere { rights, over });
    w.keep(HERE, thing.0, here.as_ref())?;
    w.change_thing(thing, |it| it.rights = here)
}

/// An older version that wrote its row since then did not know this, and left it out.
pub fn shows_here(w: &mut Write, thing: ThingId) -> Result<()> {
    let here = w.kept::<JustHere>(HERE, thing.0)?;
    if w.thing(thing)?.is_some_and(|it| it.rights != here) {
        w.change_thing(thing, |it| it.rights = here)
    } else {
        Ok(())
    }
}

/// One that is started has from its first word on no more than whoever starts it, also when it is no helper.
pub fn like(w: &mut Write, by: ThingId, new: ThingId) -> Result<()> {
    let counts = rights_of(w, by)?;
    if counts > usual_of(w, new)? { let_here(w, new, Some(counts)) } else { Ok(()) }
}

pub fn let_agents(w: &mut Write, rights: Rights) -> Result<()> {
    w.keep(RIGHTS, Uuid::nil(), Some(&rights))
}

/// The person chose what agents may do, or their first message goes out with what holds. Nobody offers that choice again.
pub fn may_is_known(w: &mut Write, nova: ThingId) -> Result<()> {
    if w.thing(nova)?.is_some_and(|it| it.asks_may) {
        w.change_thing(nova, |it| it.asks_may = false)?;
    }
    Ok(())
}

/// A device that was away brings its choice late. One that was made before the last change here counts no more. `of`: the
/// choice is for that session alone.
pub fn chosen(w: &mut Write, act: ActId, of: Option<ThingId>) -> Result<()> {
    let Some(at) = act.0.get_timestamp() else { return Ok(()) };
    let (seconds, nanos) = at.to_unix();
    // A clock that is ahead would refuse what comes after it.
    let at = (seconds as Ms * 1_000 + Ms::from(nanos / 1_000_000)).min(w.now);
    let of = of.map_or(Uuid::nil(), |it| it.0);
    let last = w.kept::<Ms>(CHOSEN, of)?.max(w.kept(CHOSEN, Uuid::nil())?);
    if last.is_some_and(|last| at + SLOW < last) {
        let words = "An older choice of what agents may do came too late. What was chosen after it still counts.";
        return refuse(NoCode::Late, words);
    }
    w.keep(CHOSEN, of, Some(&last.map_or(at, |last| last.max(at))))
}

/// Nobody sits there, or the person lets agents only read: servers do not change anything either.
pub fn reads(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(rights_of(w, thing)? == Rights::Reads || routines::alone(w, thing)?)
}

/// The person showed where the program of an agent is, or took the agent out: then the file is empty, and when it comes back
/// it has the one from before. No search would find that.
pub fn chose(w: &mut Write, agent: &str, file: Option<&String>) -> Result<()> {
    w.keep(ADDED, key(ADDED, agent), Some(&true).filter(|_| file.is_none_or(|it| !it.is_empty())))?;
    let id = key(PROGRAM, agent);
    let was: Option<String> = w.kept(PROGRAM, id)?;
    let out = was.as_ref().is_some_and(String::is_empty);
    let before: Option<String> = if out { w.kept(BEFORE, id)? } else { was };
    let gone = file.is_some_and(String::is_empty);
    w.keep(BEFORE, id, before.as_ref().filter(|_| gone))?;
    w.keep(PROGRAM, id, file.or(before.as_ref().filter(|_| out)))
}

/// The file that counts. Empty: Nova does not use it.
fn shown(core: &mut Core, agent: &dyn Agent) -> Option<String> {
    let name = agent.name();
    let kept = core.store.write(Keep::Soon, |w| {
        Ok((w.kept::<String>(PROGRAM, key(PROGRAM, name))?, w.kept::<bool>(ADDED, key(ADDED, name))?.is_some()))
    });
    // Who cannot say whether it was added has not added it.
    let (file, added) = kept.map_or((None, false), |it| it.0);
    file.or_else(|| (agent.waits_to_be_added() && !added).then(String::new))
}

/// The one at home is not named with the name of its owner.
fn short(folder: &Path) -> String {
    let home = std::env::home_dir();
    match home.and_then(|home| folder.strip_prefix(home).ok().map(Path::to_owned)) {
        Some(below) => Path::new("~").join(below).display().to_string(),
        None => folder.display().to_string(),
    }
}

/// Where a program was looked for: the folders that are there, each once.
fn looked(name: &Path) -> String {
    let mut all: Vec<PathBuf> = vec![];
    for folder in process::folders() {
        if folder.is_dir() && !all.contains(&folder) {
            all.push(folder);
        }
    }
    let all: Vec<String> = all.iter().map(|folder| short(folder)).collect();
    format!("Nova looked for {} in {}.", name.display(), all.join(", "))
}

impl Host {
    /// The programs that were chosen count from the start.
    pub fn programs(&self) {
        let mut core = self.core();
        for agent in &self.agents {
            if let (Some(name), Some(file)) = (agent.program(), shown(&mut core, &**agent)) {
                process::choose(name, Some(file.into()));
            }
        }
    }

    /// What counts is what the store has: one that came back has its file from before.
    pub(crate) fn program_chosen(&self, core: &mut Core, agent: &str) {
        if let Some(agent) = self.agents.iter().find(|a| a.name() == agent)
            && let Some(name) = agent.program()
        {
            process::choose(name, shown(core, &**agent).map(PathBuf::from));
        }
    }

    pub(crate) async fn check(self: &Arc<Self>, part: Part, by: By) -> Health {
        let began = Instant::now();
        let (give, came) = oneshot::channel();
        let (host, asked) = (self.clone(), part.clone());
        self.spawn(async move { _ = give.send(host.ask_part(asked, by).await) });
        let seen = match timeout(self.limits.check, came).await {
            Ok(Ok(seen)) => seen,
            _ => self.silent(&part),
        };
        let took_ms = began.elapsed().as_millis() as u64;
        let breaks = if part == Part::Here { self.loops.breaks() } else { vec![] };
        Health { part, is: seen.is, words: seen.words, version: seen.version, took_ms, breaks }
    }

    async fn ask_part(self: Arc<Self>, part: Part, by: By) -> Seen {
        match part {
            Part::Here => self.here().await,
            Part::Agent(name) => self.agent(&name, by).await,
            Part::Server(id) => self.server(id).await,
            Part::Github => self.github().await,
            Part::Relay => self.relay().await,
        }
    }

    /// No answer in time. What is known without one leaves some causes out.
    fn silent(&self, part: &Part) -> Seen {
        let time = match self.limits.check.as_secs() {
            0 => "in time".to_owned(),
            n => format!("within {n} seconds"),
        };
        let words = match part {
            Part::Agent(name) => {
                let program = self.agents.iter().find(|a| a.name() == name).and_then(|a| a.program());
                let there = program.and_then(process::find).is_some();
                let front = if there { "Its program is on this computer and starts, but" } else { "It" };
                format!("{front} did not answer {time}.")
            }
            Part::Server(_) => format!("It did not answer {time}. Nova goes on trying."),
            Part::Github => format!("Its program gh is on this computer, but did not answer {time}."),
            Part::Here => format!("The disk of this computer did not answer {time}."),
            Part::Relay => format!("None of the relays answered {time}. {FAR}"),
        };
        Seen::new(Is::Silent, words)
    }

    async fn agent(self: &Arc<Self>, name: &str, by: By) -> Seen {
        let Some(agent) = self.agents.iter().find(|a| a.name() == name).cloned() else {
            return Seen::new(Is::Missing, "Nova does not know this agent.");
        };
        if agent.program().is_some_and(process::is_out) {
            let there = agent.program().is_some_and(process::lies_here);
            let words = if !agent.waits_to_be_added() {
                "You took it out of Nova. Its program is still on this computer."
            } else if there {
                "Its program is on this computer. Nova does not start it before you add it."
            } else {
                return Seen::new(Is::Missing, agent.program().map(looked).unwrap_or_default());
            };
            return Seen::new(Is::Unused, words);
        }
        let info = self.look(&*self.in_use(&agent), by).await;
        if by == By::Person {
            let mut core = self.core();
            core.checks += 1;
            core.windows.values_mut().for_each(|w| w.look = None);
            drop(core);
            // They look once they signed in, and that can be as somebody else.
            if info.signed_in == Some(true) {
                self.spawn(self.clone().finds_who(self.key_in_use(name)));
            }
        }
        // The person looks again, and may have made room.
        if !info.stuck.is_empty() && info.renew.is_empty() {
            let (host, agent) = (self.clone(), agent.clone());
            self.spawn(async move { host.tries_again(&*agent).await });
        }
        let is = info.is();
        let version = info.version.unwrap_or_default();
        let words = match is {
            Is::Missing => agent.program().map(looked).unwrap_or_default(),
            Is::SignedOut => "Its program answers, and says that nobody is signed in.".into(),
            Is::Wrong if info.catalog_failed => "The program could not load its models. Try again.".into(),
            Is::Wrong if version.is_empty() => {
                "A program of that name is there, but it does not answer as this agent does.".into()
            }
            Is::Wrong => "Its program answers, but does not say whether somebody is signed in.".into(),
            _ if info.signed_in == Some(true) && agent.help().no_model => nova_model::works_with(&info.models),
            _ if info.signed_in == Some(true) => "Its program answers, and says that you are signed in.".into(),
            _ => "Its program answers.".into(),
        };
        Seen { is, words, version }
    }

    /// Starts it once more, and waits for what came of that.
    async fn server(self: &Arc<Self>, id: ServerId) -> Seen {
        let gone = || Seen::new(Is::Missing, "This is not there any more.");
        let look = |w: &mut Write| w.server(id);
        match self.write(Keep::Soon, look) {
            Ok(Some(it)) if !it.on => return Seen::new(Is::Unused, "It is switched off."),
            Ok(Some(_)) => {}
            _ => return gone(),
        }
        _ = self.write(Keep::Soon, |w| servers::perform(w, &DoServer::Try { id }));
        let tried = self.once(|| match self.write(Keep::Soon, look) {
            Ok(Some(it)) if it.works == Works::Trying => None,
            it => Some(it),
        });
        let Ok(Some(it)) = tried.await else { return gone() };
        if let Works::No(words) = it.works {
            return Seen::new(Is::Wrong, words);
        }
        let tools = if it.tools.len() == 1 { "1 tool".into() } else { format!("{} tools", it.tools.len()) };
        Seen::new(Is::Good, format!("It answers with {tools}."))
    }

    pub(crate) async fn github(self: &Arc<Self>) -> Seen {
        let sources = crate::lock(&self.control.sources).clone();
        let asks = spawn_blocking(move || sources.iter().find_map(|source| source.stands()));
        let it = asks.await.ok().flatten();
        let it = it.unwrap_or_else(|| Seen::new(Is::Unused, "Nova does not look at GitHub here."));
        if matches!(it.is, Is::Good | Is::SignedOut) {
            _ = self.write(Keep::Soon, |w| signed::is_in(w, signed::GITHUB, it.is == Is::Good));
        }
        it
    }

    async fn here(self: &Arc<Self>) -> Seen {
        let host = self.clone();
        let asks = spawn_blocking(move || {
            let wrote = host.write(Keep::Disk, |w| w.keep("health", Uuid::nil(), Some(&now())));
            if let Err(why) = wrote {
                return Seen::new(Is::Wrong, format!("Nova cannot write in its folder: {why}"));
            }
            match free(&host.folder) {
                Ok(bytes) => room(bytes as f64 / GIGA),
                Err(_) => Seen::new(Is::Good, "Nova can write here. How much room is left it could not find out."),
            }
        });
        asks.await.unwrap_or_else(|_| Seen::new(Is::Wrong, "Nova could not look at its folder."))
    }

    async fn relay(&self) -> Seen {
        let unused = || Seen::new(Is::Unused, "No phone and no other computer uses this one yet.");
        let Some(outside) = &self.outside else { return unused() };
        match outside.look().await {
            Ok(None) => unused(),
            Ok(Some(Way { relays: 0, .. })) => Seen::new(Is::Good, "Devices come in directly, without a relay."),
            Ok(Some(Way { open: true, .. })) => {
                Seen::new(Is::Good, "A relay answers, so phones and other computers can get here.")
            }
            Ok(Some(Way { relays, .. })) => {
                let which = if relays == 1 {
                    "The relay did not answer.".into()
                } else {
                    format!("None of {relays} relays answered.")
                };
                Seen::new(Is::Wrong, format!("{which} {FAR}"))
            }
            Err(_) => Seen::new(Is::Wrong, "Nova could not open the key store of this computer, or its network."),
        }
    }

    /// All of it at once, for Nova itself. Names of servers are in it, as in its other tools.
    pub async fn check_all(self: &Arc<Self>) -> String {
        let servers = self.write(Keep::Soon, |w| w.servers()).unwrap_or_default();
        let mut parts = vec![(Part::Here, self.me.name.clone())];
        parts.extend(self.agents.iter().map(|a| (Part::Agent(a.name().into()), format!("Agent {}", a.name()))));
        parts.extend(servers.into_iter().map(|it| (Part::Server(it.id), format!("Server {}", plain(&it.name)))));
        parts.extend([(Part::Github, "GitHub".into()), (Part::Relay, "The way for phones".into())]);
        let mut asks = JoinSet::new();
        for (at, (part, name)) in parts.into_iter().enumerate() {
            let host = self.clone();
            asks.spawn(async move { (at, name, host.check(part, By::Passing).await) });
        }
        let mut all = asks.join_all().await;
        all.sort_by_key(|(at, ..)| *at);
        let line = |(_, name, it): &(usize, String, Health)| {
            let version = if it.version.is_empty() { String::new() } else { format!(" {}", it.version) };
            format!("- {name}{version}: {}. {}", it.is.words(), clean(&it.words, 400))
        };
        let mut lines: Vec<String> = all.iter().map(line).collect();
        lines.extend(self.devices_told().await);
        lines.join("\n")
    }

    async fn devices_told(&self) -> Vec<String> {
        let Some(outside) = &self.outside else { return vec![] };
        let Ok(Ok(Some(way))) = timeout(self.limits.check, outside.look()).await else { return vec![] };
        let core = self.core();
        let one = |id: &String| {
            let Some(it) = core.devices.iter().find(|it| it.id == *id) else {
                return "- A device that may come in: it was never heard since.".to_owned();
            };
            let min = (now() - it.heard).max(0) / 60_000;
            let stands = if it.here { "has a window open now".into() } else { format!("last heard {min} min ago") };
            format!("- Device {}: {stands}.", plain(&it.name))
        };
        way.may.iter().map(one).collect()
    }
}

const FAR: &str = "This computer has no network, or lets nothing out. Work here goes on without it; phones and other \
                   computers do not get here until it is back.";

fn room(free: f64) -> Seen {
    if free < ROOM {
        let words = format!("Only {free:.1} GB are free. Make room: with a full disk nothing can be kept.");
        return Seen::new(Is::Wrong, words);
    }
    Seen::new(Is::Good, format!("Nova can write here, and {free:.0} GB are free."))
}

/// Bytes that this person can still write there.
pub fn free(folder: &Path) -> io::Result<u64> {
    disk(folder).map(|it| it[0])
}

/// The same, and how many there are in all.
#[cfg(unix)]
pub fn disk(folder: &Path) -> io::Result<[u64; 2]> {
    use std::os::unix::ffi::OsStrExt;
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: the text ends with a zero and lives longer than the call, which fills `about` whole or fails.
    let about = unsafe {
        let mut about: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(folder.as_ptr(), &raw mut about) != 0 {
            return Err(io::Error::last_os_error());
        }
        about
    };
    #[allow(clippy::unnecessary_cast, reason = "another size on another system")]
    Ok([about.f_bavail as u64, about.f_blocks as u64].map(|it| it * about.f_frsize as u64))
}

#[cfg(windows)]
pub fn disk(folder: &Path) -> io::Result<[u64; 2]> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let [mut free, mut all] = [0; 2];
    // SAFETY: the text ends with a zero, and both numbers live until the call is over.
    let done = unsafe { GetDiskFreeSpaceExW(folder.as_ptr(), &raw mut free, &raw mut all, std::ptr::null_mut()) };
    if done == 0 { Err(io::Error::last_os_error()) } else { Ok([free, all]) }
}

/// What an agent said is used of its plan.
const USED: &str = "used";
/// Of whom that is, as numbers: who was signed in there when that was looked at last.
const PLAN_OF: &str = "plan-of";

const PACE: &str = "pace";
/// So much time of a model says how fast it is. What came before that weighs half.
const LATELY: u64 = 10 * 60_000;

/// A turn went well, and its model wrote so much in so much time of its own. Without a model it is the one that the agent
/// said last.
pub(crate) fn paced(w: &mut Write, thing: ThingId, by: (&str, Option<String>), tokens: u64, ms: u64) -> Result<()> {
    let (agent, model) = by;
    let said = w.thing(thing)?.and_then(|it| it.answers).filter(|it| it.agent == agent);
    let Some(model) = model.or(said.and_then(|it| it.model)).filter(|_| ms > 0) else { return Ok(()) };
    let id = key(PACE, &format!("{agent} {model}"));
    let was = w.kept(PACE, id)?.unwrap_or_else(|| Pace { agent: agent.into(), model, tokens: 0, ms: 0 });
    w.keep(PACE, id, Some(&lately(was, tokens, ms)))
}

fn lately(was: Pace, tokens: u64, ms: u64) -> Pace {
    let part = if was.ms > LATELY { 2 } else { 1 };
    Pace { tokens: was.tokens / part + tokens, ms: was.ms / part + ms, ..was }
}

/// Each question starts a program and goes to its maker, so it is not asked more often, whoever presses.
const OFTEN: Duration = Duration::from_secs(60);

impl Host {
    /// Asks every program that has a plan, all at once.
    pub(crate) async fn ask_plans(self: Arc<Self>) -> Vec<Used> {
        let mut asks = JoinSet::new();
        for key in self.sign_ins() {
            if !self.wants_a_sign_in(&key) && self.next_ask(&key, false).is_some() {
                asks.spawn(self.clone().ask_plan(key));
            }
        }
        asks.join_all().await;
        self.core().plans.clone()
    }

    fn next_ask(&self, key: &str, later: bool) -> Option<Duration> {
        next_ask(&mut self.core().plans_asked, key, Instant::now(), later)
    }

    async fn ask_plan(self: Arc<Self>, key: String) {
        let Some(agent) = self.agent_of(&key) else { return };
        // Whoever is signed in can change in the program itself, and nobody tells Nova. What was said meanwhile is of nobody, and
        // is asked once more.
        for _ in 0..2 {
            let (programs, known) = {
                let mut core = self.core();
                (core.changes(&key), core.plan_of(&key))
            };
            let before = if known.is_some() { known } else { self.who_is_in(&*agent).await };
            let mut said = self.asking(&*agent, agent.plan()).await;
            for it in said.iter_mut().flat_map(|it| &mut it.others) {
                it.whose = self.whose(it).await;
            }
            let who = self.who_is_in(&*agent).await;
            let mut core = self.core();
            // It can be about the account before. Whoever asks next need not wait.
            if core.changes(&key) != programs {
                core.plans_asked.remove(&key);
                return;
            }
            match who {
                Some(who) => {
                    self.in_now(&mut core, &key, who);
                    if !before.is_some_and(|it| it.is(who)) {
                        continue;
                    }
                }
                // Nobody can say who is there now, and somebody else was found there since it was asked.
                None if core.plan_of(&key) != known => continue,
                None => {}
            }
            if let Some(said) = said {
                if who.is_none() {
                    core.plan_of_no_name(&key);
                }
                core.plan(Used { agent: key, at: now(), of: who.and_then(|it| it.mark), ..said });
            }
            return;
        }
    }

    /// Whether the agent of that maker spends the same plan, in any of its sign-ins. Another it is only when all of them say so.
    async fn whose(self: &Arc<Self>, it: &mut Theirs) -> Whose {
        let Some((name, who)) = it.who.take() else { return Whose::Untold };
        let mut another = None;
        for key in self.sign_ins().into_iter().filter(|key| of_account(key).0 == name) {
            let Some(agent) = self.agent_of(&key) else { continue };
            match self.asking(&*agent, agent.who(nova_agents::Key::passing())).await.and_then(|it| it.same(who)) {
                Some(true) => return Whose::Same(key),
                Some(false) => another = another.or(Some(true)),
                None => another = Some(false),
            }
        }
        if another == Some(true) { Whose::Another(name) } else { Whose::Untold }
    }

    /// A turn of this one ended, so it has used some of its plan. One that tells it in its talk is not asked.
    pub(crate) fn plan_after(self: &Arc<Self>, key: &str) {
        if self.agent_of(key).is_some_and(|it| it.plan_after()) {
            self.plan_soon(key);
        }
    }

    /// Whoever is signed in there can have changed without a word to Nova.
    pub(crate) async fn finds_who(self: Arc<Self>, key: String) {
        self.told_who(&key, |core, who| who.is_some_and(|who| self.in_now(core, &key, who))).await;
    }

    /// Who is in there now. What is said while somebody signs in or out can be about the one before, so it is asked once more then.
    /// `hears` says whether the plan has to be asked.
    pub(crate) async fn told_who(
        self: &Arc<Self>,
        key: &str,
        hears: impl FnOnce(&mut Core, Option<Who>) -> bool + Send,
    ) {
        let Some(agent) = self.agent_of(key) else { return };
        for _ in 0..3 {
            let programs = self.core().changes(key);
            let who = self.who_is_in(&*agent).await;
            let mut core = self.core();
            if core.changes(key) == programs {
                let asks = hears(&mut core, who);
                drop(core);
                if asks {
                    self.plan_soon(key);
                }
                return;
            }
        }
    }

    /// This one is signed in there now, so what is used of the plan of somebody else is not said any more, and it is asked.
    pub(crate) fn is_in(self: &Arc<Self>, key: &str, who: Option<Who>) {
        if who.is_some_and(|who| self.in_now(&mut self.core(), key, who)) {
            self.plan_soon(key);
        }
    }

    /// The same, and whether its plan has to be asked. A limit that somebody else met there holds up nobody any more.
    fn in_now(&self, core: &mut Core, key: &str, who: Who) -> bool {
        if core.plan_of(key).is_some_and(|was| was.same(who) == Some(false)) {
            self.swarm.another_account(key);
        }
        core.plan_is_of(key, who)
    }

    /// Asks as soon as it may be asked again.
    pub(crate) fn plan_soon(self: &Arc<Self>, key: &str) {
        let Some(wait) = self.next_ask(key, true) else { return };
        let (host, key) = (self.clone(), key.to_owned());
        self.spawn(async move {
            tokio::time::sleep(wait).await;
            host.ask_plan(key).await;
        });
    }
}

/// What an engine begins with can be of somebody who is not in any more. Nobody has to press for that.
pub(crate) async fn whose_plans(host: Arc<Host>) {
    let all: Vec<_> = host.core().plans.iter().map(|it| it.agent.clone()).collect();
    for key in all {
        host.clone().finds_who(key).await;
    }
}

/// How long this one has to wait until it may be asked again, and it counts as asked then. Nothing: somebody waits already,
/// or the one who wants to know does not wait that long (`later`), and then it counts as nothing.
fn next_ask(asked: &mut HashMap<String, Instant>, key: &str, now: Instant, later: bool) -> Option<Duration> {
    let wait = waits(asked.get(key).copied(), now).filter(|wait| later || wait.is_zero())?;
    asked.insert(key.into(), now + wait);
    Some(wait)
}

fn waits(last: Option<Instant>, now: Instant) -> Option<Duration> {
    match last {
        Some(last) if last > now => None,
        Some(last) => Some((last + OFTEN).saturating_duration_since(now)),
        None => Some(Duration::ZERO),
    }
}

/// What is known of a plan from now on. One that was not said this time stands as it was said last, and is as old as it is.
fn stands(old: Option<&Used>, it: Used) -> Used {
    match old {
        Some(old) if !it.no.is_empty() => Used { no: it.no, ..old.clone() },
        _ => it,
    }
}

/// Whether it says something else, or the same a good while later.
fn news(old: &Used, it: &Used) -> bool {
    it.at - old.at >= 60_000 || *old != Used { at: old.at, ..it.clone() }
}

/// Letters of what a device may call itself.
const NAME: usize = 40;

impl Core {
    /// What was said before this engine began. Each stretch says itself until when it counts.
    pub fn read_plans(&mut self) {
        let all = self.store.write(Keep::Soon, |w| w.all_kept::<Used>(USED));
        self.plans = all.map(|(all, _)| all.into_iter().map(|(_, it)| it).collect()).unwrap_or_default();
        self.plans.sort_by(|a, b| a.agent.cmp(&b.agent));
    }

    /// An agent said what is used of its plan, and that is the one `of` this account. Only the owner's windows hear it.
    pub fn used(&mut self, agent: &str, spans: Vec<Span>, plan: String, of: Option<u16>) {
        // In a turn a program says only its stretches.
        let old = self.plans.iter().find(|old| old.agent == agent && old.of == of);
        let amounts = old.map(|old| old.amounts.clone()).unwrap_or_default();
        self.plan(Used { agent: agent.into(), at: now(), spans, plan, amounts, of, ..Used::default() });
    }

    fn plan(&mut self, it: Used) {
        let it = stands(self.plans.iter().find(|old| old.agent == it.agent), it);
        let same = |old: &Used| old.agent == it.agent;
        // A program says the same many times in a turn. That it still is so counts as well: it says how old the numbers are.
        if self.plans.iter().any(|old| same(old) && !news(old, &it)) {
            return;
        }
        _ = self.store.write(Keep::Soon, |w| w.keep(USED, key("plan", &it.agent), Some(&it)));
        self.plans.retain(|old| !same(old));
        self.plans.push(it);
        self.plans.sort_by(|a, b| a.agent.cmp(&b.agent));
        self.plans_move.notify_one();
        let down = Down::Plans(self.plans.clone());
        self.send(&down, |w| w.watches && w.guest.is_none());
    }

    /// Who was signed in there when that was looked at last. Nothing: nobody could tell. Whose the numbers are they say
    /// themselves (`Used::of`).
    pub fn plan_of(&mut self, agent: &str) -> Option<Who> {
        self.store.write(Keep::Soon, |w| w.kept(PLAN_OF, key("plan", agent))).ok()?.0
    }

    /// This one is signed in there now. What is known of the plan of anybody else is forgotten. The answer is whether it has to
    /// be asked: also when nobody could say whose the numbers are, and until then these stay. Where there are none nobody has
    /// looked, and a question would only hold up a newer program.
    pub fn plan_is_of(&mut self, agent: &str, who: Who) -> bool {
        let was = self.plan_of(agent);
        if was != Some(who) {
            _ = self.store.write(Keep::Soon, |w| w.keep(PLAN_OF, key("plan", agent), Some(&who)));
        }
        let Some(of) = self.plans.iter().find(|it| it.agent == agent).map(|it| it.of) else { return false };
        let other = was.is_some_and(|it| !it.is(who)) || of.map_or(was.is_none(), |it| Some(it) != who.mark);
        if other {
            self.forget_plan(agent);
        }
        other || of != who.mark
    }

    /// Whoever is in there now has no name that anybody could tell, so the last one who had one counts as gone. The numbers stay:
    /// they say themselves whose they are.
    pub fn plan_of_no_name(&mut self, agent: &str) {
        if self.plan_of(agent).is_some() {
            _ = self.store.write(Keep::Soon, |w| w.keep::<Who>(PLAN_OF, key("plan", agent), None));
        }
    }

    /// Nobody is signed in there any more.
    pub fn plan_of_nobody(&mut self, agent: &str) {
        if self.plans.iter().any(|it| it.agent == agent) {
            self.forget_plan(agent);
        }
    }

    /// Whose plan it was is not here any more. Whoever asks next need not wait.
    pub fn forget_plan(&mut self, agent: &str) {
        _ = self.store.write(Keep::Soon, |w| w.keep::<Used>(USED, key("plan", agent), None));
        self.plans.retain(|it| it.agent != agent);
        self.plans_asked.remove(agent);
        self.plans_move.notify_one();
        self.send(&Down::Plans(self.plans.clone()), |w| w.watches && w.guest.is_none());
    }

    pub fn paces(&mut self) -> Result<Vec<Pace>> {
        let all = self.store.write(Keep::Soon, |w| w.all_kept(PACE))?.0;
        Ok(all.into_iter().map(|(_, it)| it).collect())
    }

    /// Every window of the owner hears what agents may do from now on.
    pub fn say_rights(&mut self) {
        if let Ok((rights, _)) = self.store.write(Keep::Soon, |w| rights(w)) {
            self.send(&Down::Rights(rights), |w| w.watches && w.guest.is_none());
        }
    }

    /// What was known of them before this engine began. Nobody of them is here yet.
    pub fn read_devices(&mut self) {
        let all = self.store.write(Keep::Soon, |w| w.all_kept::<Device>(DEVICE));
        let all = all.map(|(all, _)| all).unwrap_or_default();
        self.devices = all.into_iter().map(|(_, it)| Device { here: false, ..it }).collect();
    }

    /// A window of the owner on another device opened, or the last one of it closed.
    pub fn device(&mut self, id: &str, name: Option<&str>) {
        let here = name.is_some() || self.windows.values().any(|w| w.device.as_deref() == Some(id));
        let at = self.devices.iter().position(|it| it.id == id).unwrap_or_else(|| {
            let it = Device { id: id.into(), name: String::new(), here: false, heard: 0 };
            self.devices.push(it);
            self.devices.len() - 1
        });
        let it = &mut self.devices[at];
        if let Some(name) = name {
            it.name = clean(name, NAME);
        }
        (it.here, it.heard) = (here, now());
        self.keep_device(at);
        self.say_devices();
    }

    pub fn say_devices(&mut self) {
        let down = Down::Devices(self.devices.clone());
        self.send(&down, |w| w.watches && w.guest.is_none());
    }

    /// Something came from it. The windows do not need to know, but an engine that is killed should.
    pub fn device_said(&mut self, id: &str) {
        if let Some(at) = self.devices.iter().position(|it| it.id == id)
            && now() - self.devices[at].heard >= NOTED
        {
            self.devices[at].heard = now();
            self.keep_device(at);
        }
    }

    fn keep_device(&mut self, at: usize) {
        let it = self.devices[at].clone();
        _ = self.store.write(Keep::Soon, |w| w.keep(DEVICE, key(DEVICE, &it.id), Some(&it)));
    }
}

/// How long a part may take.
pub const PATIENCE: Duration = Duration::from_millis(nova_model::health::PATIENCE_MS);

#[cfg(test)]
mod tests {
    use super::*;

    /// An older version writes a row with only what it knows.
    #[test]
    fn what_was_chosen_for_one_session_outlives_an_older_version() -> Result<()> {
        use nova_model::{Kind, Thing, WorkspaceId};
        let folder = tempfile::tempdir()?;
        let mut store = nova_store::Store::open(&folder.path().join("nova.db"))?;
        let thing = ThingId::new();
        store.write(Keep::Soon, |w| {
            let row = Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, "Taxes".into(), w.now);
            w.put_thing(row.clone())?;
            let_here(w, thing, Some(Rights::Reads))?;
            let here = w.thing(thing)?.and_then(|it| it.rights);
            assert_eq!(here, Some(JustHere { rights: Rights::Reads, over: Rights::All }));
            w.put_thing(row)?;
            assert_eq!(rights_of(w, thing)?, Rights::Reads);
            shows_here(w, thing)?;
            assert_eq!(w.thing(thing)?.and_then(|it| it.rights), here);
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn what_was_chosen_for_one_agent_outlives_an_older_version() -> Result<()> {
        use nova_model::{Pick, Thing, WorkspaceId};
        let folder = tempfile::tempdir()?;
        let mut store = nova_store::Store::open(&folder.path().join("nova.db"))?;
        let (nova, thing, helper) = (ThingId::new(), ThingId::new(), ThingId::new());
        let row = |id, agent: Option<&str>| {
            let pick = agent.map(|agent| Pick { agent: agent.into(), model: None, effort: None });
            Thing::new(id, WorkspaceId::new(), Kind::Thread { pick }, "Taxes".into(), 0)
        };
        store.write(Keep::Soon, |w| {
            w.put_thing(row(nova, None))?;
            w.put_thing(row(thing, Some("codex@2")))?;
            w.put_thing(Thing { from: Some(thing), ..row(helper, Some("claude")) })?;
            let_agents(w, Rights::Asks)?;
            let_agent(w, nova, "codex", Some(Rights::Reads))?;
            let_agent(w, nova, "claude", Some(Rights::All))?;
            let differs = w.thing(nova)?.map(|it| it.differs);
            w.put_thing(row(nova, None))?;
            // Of all its accounts, and a helper that may more by itself may no more than who started it.
            assert_eq!((rights_of(w, thing)?, rights_of(w, helper)?), (Rights::Reads, Rights::Reads));
            assert_eq!(rights_with(w, thing, Some("claude"))?, Rights::All, "another one takes it over");
            shows_differs(w, nova)?;
            assert_eq!(w.thing(nova)?.map(|it| it.differs), differs);
            Ok(())
        })?;
        Ok(())
    }

    #[test]
    fn a_disk_that_is_nearly_full_is_not_good() {
        assert_eq!(room(0.4).is, Is::Wrong);
        assert!(room(0.4).words.contains("0.4 GB"));
        assert_eq!(room(200.0).is, Is::Good);
        assert!(free(&std::env::temp_dir()).unwrap() > 0);
        assert!(free(Path::new("/nova/is/not/there")).is_err());
    }

    /// Numbers that did not change stood there as thirty hours old, though their maker had just been asked.
    #[test]
    fn the_same_numbers_a_minute_later_are_news_because_they_say_how_old_they_are() {
        let span = Span { minutes: Some(300), model: String::new(), percent: 34, until: None };
        let used = |at, percent| Used {
            agent: "a".into(),
            at,
            spans: vec![Span { percent, ..span.clone() }],
            ..Used::default()
        };
        assert!(!news(&used(0, 34), &used(59_000, 34)));
        assert!(news(&used(0, 34), &used(1_000, 35)));
        assert!(news(&used(0, 34), &used(60_000, 34)));
    }

    #[test]
    fn why_a_plan_was_not_said_stands_beside_what_was_said_last() {
        let span = Span { minutes: None, model: String::new(), percent: 34, until: None };
        let old = Used { agent: "a".into(), at: 1, spans: vec![span], ..Used::default() };
        let no = Used { agent: "a".into(), at: 9, no: "Not signed in.".into(), ..Used::default() };
        let both = stands(Some(&old), no.clone());
        assert_eq!((both.at, &both.spans, &both.no), (1, &old.spans, &no.no));
        assert!(news(&old, &both));
        assert_eq!(stands(Some(&both), old.clone()), old, "it says it again");
        assert_eq!(stands(None, no.clone()), no);
    }

    /// After each turn it is asked, but only once a minute, and then for all turns since.
    #[test]
    fn who_was_just_asked_is_asked_once_more_when_the_minute_is_over() {
        let now = Instant::now();
        let second = Duration::from_secs(1);
        assert_eq!(waits(None, now), Some(Duration::ZERO));
        assert_eq!(waits(Some(now), now + 20 * second), Some(40 * second));
        assert_eq!(waits(Some(now + 40 * second), now), None, "somebody waits already");
        assert_eq!(waits(Some(now), now + 90 * second), Some(Duration::ZERO));
    }

    /// Ten seconds after a turn the person looks at the page. What the next turn uses was then never asked.
    #[test]
    fn a_look_in_between_takes_the_place_of_nobody() {
        let (mut asked, now, second) = (HashMap::new(), Instant::now(), Duration::from_secs(1));
        let mut asks = |at: u32, later| next_ask(&mut asked, "claude", now + at * second, later);
        assert_eq!(asks(0, true), Some(Duration::ZERO), "a turn ended");
        assert_ne!(asks(10, false), Some(Duration::ZERO), "it was just asked");
        assert_eq!(asks(20, true), Some(40 * second), "and another one ended");
        assert_eq!(asks(30, true), None, "that one asks for both");
        assert_ne!(asks(110, false), Some(Duration::ZERO), "it was asked fifty seconds ago");
        assert_eq!(asks(121, false), Some(Duration::ZERO));
    }

    /// A model can become faster, and a day of old turns must not hide it.
    #[test]
    fn how_fast_a_model_is_is_told_by_what_it_did_lately() {
        let mut it = Pace { agent: "a".into(), model: "big".into(), tokens: 0, ms: 0 };
        let mut turn = |tokens, ms| {
            it = lately(it.clone(), tokens, ms);
            (it.tokens, it.ms)
        };
        assert_eq!(turn(4_000, 400_000), (4_000, 400_000));
        assert_eq!(turn(4_000, 400_000), (8_000, 800_000));
        assert_eq!(turn(20_000, 200_000), (24_000, 600_000));
    }

    #[test]
    fn a_folder_at_home_is_named_without_its_owner() {
        let home = std::env::home_dir().unwrap();
        assert_eq!(short(&home.join("bin")), Path::new("~").join("bin").display().to_string());
        assert!(!looked(Path::new("claude")).contains(&home.display().to_string()));
    }
}
