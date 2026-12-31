//! Several sign-ins of the person at one agent. The first is where its program has it anyway, and Nova leaves that alone. Each
//! other one is a folder of Nova that the maker's program is pointed to, and only that program ever reads or writes there.
//!
//! Every run asks here which one it has, and keeps it to its end: the one that was chosen for its session, else that of whoever
//! started it, else the one in use. Only a press of the person changes which one that is: not a limit, not a sign-in that is
//! over, not a folder that is gone.

<<<<<<< the-base
use crate::{Host, decisions::clean, tools::refuse};
use nova_agents::{Agent, Key};
use nova_model::health::Who;
||||||| 993d694b1b
use crate::{Host, decisions::clean, tools::refuse};
use nova_agents::Agent;
=======
use crate::{Host, decisions, decisions::clean, tools::refuse};
use nova_agents::Agent;
>>>>>>> as-it-was
use nova_model::{
<<<<<<< the-base
    ACCOUNT_LETTERS, Account, Accounts, AgentInfo, Body, DoAccount, Item, KEEPS_ACCOUNT, Kind, NoCode, Pick, Stage,
    Thing, ThingId, account_folder, account_key, gone, of_account, unnamed,
||||||| 993d694b1b
    ACCOUNT_LETTERS, Account, Accounts, AgentInfo, DoAccount, NoCode, Pick, ThingId, account_folder, account_key, gone,
    of_account, unnamed,
=======
    ACCOUNT_LETTERS, Account, Accounts, AgentInfo, DoAccount, Does, Kind, NoCode, Pick, Soon, Thing, ThingId,
    Workspace, account_folder, account_key, gone, of_account, unnamed,
>>>>>>> as-it-was
};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{sync::oneshot, task::JoinSet};
use uuid::Uuid;

const ACCOUNTS: &str = "accounts";
<<<<<<< the-base
/// What this store makes the names of accounts into numbers with, once. It never leaves it.
const KEY: &str = "accounts-key";
/// With whom a talk was, as such numbers.
const HEARD: &str = "talk-heard";

/// A program had this talk with this sign-in. What it was called to go on with can be gone, and this still stands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    run: Uuid,
    /// Nothing: nobody could tell, or it was before Nova wrote that down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    who: Option<Who>,
    /// The person let it be told to `who`, and to nobody else. Without a name: as long as nobody can tell who is there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    lets: bool,
}

impl Heard {
    pub fn by(who: Option<Who>) -> Self {
        Self { run: Uuid::new_v4(), who, lets: false }
    }

    pub fn lets(who: Option<Who>) -> Self {
        Self { lets: true, ..Self::by(who) }
    }
}

pub enum May {
    Yes,
    /// Nobody can tell, and its program has one sign-in at most.
    Single,
    Another,
    Unknown,
}

pub fn heard(w: &Write, thing: ThingId, key: &str) -> Result<Option<Heard>> {
    w.kept(HEARD, Uuid::new_v5(&thing.0, key.as_bytes()))
}

pub fn hears(w: &mut Write, thing: ThingId, key: &str, it: Option<&Heard>) -> Result<()> {
    w.keep(HEARD, Uuid::new_v5(&thing.0, key.as_bytes()), it)
}

/// A talk from before Nova wrote that down was heard by somebody too.
pub fn had(w: &mut Write, thing: ThingId, key: &str) -> Result<()> {
    if w.talk(thing, key)? != (None, 0) && heard(w, thing, key)?.is_none() {
        hears(w, thing, key, Some(&Heard::by(None)))?;
    }
    Ok(())
}
||||||| 993d694b1b
=======
/// Under this name the store keeps what was chosen for a session or in a project. Their rows show it, and an older version
/// that writes one of them leaves it out.
const OWN: &str = "own-accounts";
/// Of a session that has one which was removed since. No other one takes its place.
pub const REMOVED: &str = "The account of this session was removed. Choose another one, and it goes on.";
>>>>>>> as-it-was

/// What the store keeps of one agent. Nobody who has one sign-in has any of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// How the person calls the first one.
    first: String,
    more: Vec<One>,
    uses: String,
    /// The highest number that was ever given: a folder never becomes that of another one.
    last: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct One {
    id: String,
    name: String,
    /// Nobody was signed in there yet.
    new: bool,
}

impl Kept {
    fn has(&self, id: &str) -> bool {
        id.is_empty() || self.more.iter().any(|it| it.id == id)
    }

    fn name(&self, id: &str) -> String {
        let own =
            if id.is_empty() { Some(&self.first) } else { self.more.iter().find(|it| it.id == id).map(|it| &it.name) };
        own.filter(|it| !it.is_empty()).cloned().unwrap_or_else(|| unnamed(id))
    }

    fn all(&self) -> impl Iterator<Item = &str> {
        std::iter::once("").chain(self.more.iter().map(|it| &*it.id))
    }

    /// The one that waits for its first sign-in, or the next number.
    fn next(&self) -> String {
        self.more.iter().find(|it| it.new).map_or_else(|| (self.last.max(1) + 1).to_string(), |it| it.id.clone())
    }
}

fn id(agent: &str) -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_OID, format!("nova {ACCOUNTS} {agent}").as_bytes())
}

fn kept(w: &Write, agent: &str) -> Result<Kept> {
    Ok(w.kept(ACCOUNTS, id(agent))?.unwrap_or_default())
}

<<<<<<< the-base
/// A turn runs with the only account of this agent or is about to, or something that such a turn left behind.
fn at_work(w: &Write, agent: &str) -> Result<bool> {
    if w.running_with(agent)? {
        return Ok(true);
    }
    // Between two turns of a goal Nova runs its command, and nobody is busy.
    let goes_on = |it: &Thing| it.goal.as_ref().is_some_and(|goal| goal.is == Stage::Works);
    let its = |it: Thing| if let Kind::Thread { pick } = it.kind { pick } else { None };
    if w.copied()?.into_iter().filter(goes_on).filter_map(its).any(|it| it.agent == agent) {
        return Ok(true);
    }
    for id in w.busy()? {
        let Some(it) = w.thing(id)?.filter(|it| it.busy() || it.background.is_some()) else { continue };
        let chosen = if let Kind::Thread { pick } = &it.kind { pick.clone() } else { None };
        if it.background.is_some() && it.answers.clone().or(chosen.clone()).is_some_and(|it| it.agent == agent) {
            return Ok(true);
        }
        if !it.busy() {
            continue;
        }
        // What was just sent has no turn yet.
        let comes = |it: Item| if let Body::Said(said) = it.body { Some(said) } else { None };
        let mut comes = w.unfinished(id)?.into_iter().filter_map(comes);
        if comes.any(|said| said.pick.or(chosen.clone()).is_some_and(|it| it.agent == agent)) {
            return Ok(true);
        }
    }
    Ok(false)
}

||||||| 993d694b1b
=======
pub fn several(w: &Write, agent: &str) -> Result<bool> {
    Ok(!kept(w, agent)?.more.is_empty())
}

>>>>>>> as-it-was
/// What the person does with one.
pub fn perform(w: &mut Write, it: &DoAccount) -> Result<crate::acts::Then> {
    let (DoAccount::New { agent, account }
    | DoAccount::Name { agent, account, .. }
    | DoAccount::Use { agent, account }
    | DoAccount::Remove { agent, account }) = it
    else {
        if at_work(w, it.agent())? {
            return refuse(NoCode::Late, KEEPS_ACCOUNT);
        }
        crate::said::is_out(w, it.agent())?;
        return Ok(None);
    };
    let mut all = kept(w, agent)?;
    if !matches!(it, DoAccount::New { .. }) && !all.has(account) {
        return refuse(NoCode::Missing, "This account is not there any more.");
    }
    match it {
        // Pressed twice, or in two windows: it is one.
        DoAccount::New { .. } if all.has(account) => return Ok(None),
        DoAccount::New { .. } => {
            if *account != all.next() {
                return refuse(NoCode::Late, "Another account came meanwhile. Press again.");
            }
            all.last = account.parse().unwrap_or(all.last);
            all.more.push(One { id: account.clone(), name: String::new(), new: true });
        }
        DoAccount::Name { name, .. } => {
            let name = clean(name, ACCOUNT_LETTERS);
            match all.more.iter_mut().find(|it| it.id == *account) {
                Some(one) => one.name = name,
                None => all.first = name,
            }
        }
        DoAccount::Use { .. } => all.uses.clone_from(account),
        DoAccount::Remove { .. } if account.is_empty() => {
            return refuse(NoCode::Invalid, "The first account is the program's own. Sign out of it instead.");
        }
        DoAccount::Remove { .. } if all.uses == *account => {
            return refuse(NoCode::Invalid, "This account is in use. Switch to another one first.");
        }
        DoAccount::Remove { .. } if w.running_with(&account_key(agent, account))? => {
            return refuse(NoCode::Late, "A turn still uses this account. Wait for it to finish, then try again.");
        }
<<<<<<< the-base
        DoAccount::Remove { .. } => all.more.retain(|it| it.id != *account),
        DoAccount::SignsOut { .. } => {}
||||||| 993d694b1b
        DoAccount::Remove { .. } => all.more.retain(|it| it.id != *account),
=======
        DoAccount::Remove { .. } => {
            all.more.retain(|it| it.id != *account);
            // Nothing new begins with it. A session that has it says so and asks.
            for project in w.workspaces()? {
                let mut own = own(w, project.id.0)?;
                if own.get(agent) == Some(account) {
                    own.remove(agent);
                    remembers(w, project, own)?;
                }
            }
        }
>>>>>>> as-it-was
    }
    w.keep(ACCOUNTS, id(agent), Some(&all))?;
    Ok(None)
}

/// The id of the account at each agent.
type Own = BTreeMap<String, String>;

fn own(w: &Write, of: Uuid) -> Result<Own> {
    Ok(w.kept(OWN, of)?.unwrap_or_default())
}

fn has_own(w: &mut Write, thing: ThingId, all: &Own) -> Result<()> {
    w.keep(OWN, thing.0, Some(all).filter(|it| !it.is_empty()))?;
    shows(w, thing)
}

/// A new session in this project begins with these.
fn remembers(w: &mut Write, project: Workspace, all: Own) -> Result<()> {
    w.keep(OWN, project.id.0, Some(&all).filter(|it| !it.is_empty()))?;
    w.put_workspace(Workspace { own_accounts: all, ..project })
}

/// After an older version, which leaves it out where it writes a row. Of a session its next turn sees to it.
pub fn pick_up(w: &mut Write) -> Result<()> {
    let mut all: BTreeMap<_, Own> = w.all_kept(OWN)?.into_iter().collect();
    if all.is_empty() {
        return Ok(());
    }
    for it in w.workspaces()? {
        let own_accounts = all.remove(&it.id.0).unwrap_or_default();
        if it.own_accounts != own_accounts {
            w.put_workspace(Workspace { own_accounts, ..it })?;
        }
    }
    Ok(())
}

/// An older version that wrote its row since then did not know this, and left it out.
pub fn shows(w: &mut Write, thing: ThingId) -> Result<()> {
    let all = own(w, thing.0)?;
    if w.thing(thing)?.is_some_and(|it| it.own_accounts != all) {
        w.change_thing(thing, |it| it.own_accounts = all)?;
    }
    Ok(())
}

/// The person chose this one for a session. Also one that was removed meanwhile: then it says so, and has no other one.
pub fn here(w: &mut Write, it: &Thing, agent: &str, account: &str) -> Result<()> {
    if of_account(&account_key(agent, account)) != (agent, account) {
        return refuse(NoCode::Invalid, "There is no such account.");
    }
    let mut all = own(w, it.id.0)?;
    let other = all.insert(agent.into(), account.into()).is_none_or(|was| was != account);
    has_own(w, it.id, &all)?;
    if other {
        decisions::chose(w, it.id, &Does::Model)?;
    }
    // At a limit it is the way on for this session, and says nothing about the next one.
    let learns = it.from.is_none() && it.routine.is_none() && it.limit.is_none() && kept(w, agent)?.has(account);
    if let Some(project) = w.workspace(it.workspace)?.filter(|it| learns && it.folder.is_some()) {
        let mut all = own(w, project.id.0)?;
        if all.insert(agent.into(), account.into()).is_none_or(|was| was != account) {
            remembers(w, project, all)?;
        }
    }
    Ok(())
}

/// A new session begins with what its project has. `by`: whoever starts it. In the same project it has what was chosen for that
/// one, and a helper asks there again each time.
pub fn born(w: &mut Write, new: ThingId, by: Option<ThingId>) -> Result<()> {
    let Some(it) = w.thing(new)? else { return Ok(()) };
    let mut all = own(w, it.workspace.0)?;
    if let Some(by) = by.map_or(Ok(None), |by| w.thing(by))?.filter(|by| by.workspace == it.workspace) {
        match &it.kind {
            _ if it.from.is_none() => all.extend(own(w, by.id.0)?),
            Kind::Thread { pick: Some(pick) } if theirs(w, by.id, &pick.agent)?.is_some() => return Ok(()),
            _ => {}
        }
    }
    if all.is_empty() { Ok(()) } else { has_own(w, new, &all) }
}

/// The one that an agent names for a helper: as the person calls it, or by its number.
pub fn named(w: &mut Write, helper: ThingId, agent: &str, said: &str) -> Result<()> {
    let (all, said) = (kept(w, agent)?, said.trim().to_lowercase());
    let called = all.all().find(|id| all.name(id).to_lowercase() == said);
    let Some(id) = called.or_else(|| all.all().find(|id| said == if id.is_empty() { "1" } else { *id })) else {
        let all: Vec<_> = all.all().map(|id| crate::tools::plain(&all.name(id))).collect();
        return refuse(NoCode::Missing, format!("There is no such account of {agent}. There are: {}.", all.join(", ")));
    };
    let mut own = own(w, helper.0)?;
    own.insert(agent.into(), id.into());
    has_own(w, helper, &own)
}

/// With which sign-in this session runs next.
pub fn resolve(w: &Write, thing: ThingId, pick: &Pick) -> Result<Pick> {
    let (agent, _) = of_account(&pick.agent);
    let id = chosen(w, thing, agent)?;
    else_in_use(w, pick, id)
}

/// The same for a tab that is no session yet.
pub fn ahead(w: &Write, soon: &Soon) -> Result<Pick> {
    let (agent, _) = of_account(&soon.pick.agent);
    let id = soon.account.clone().or(own(w, soon.workspace.0)?.remove(agent));
    else_in_use(w, &soon.pick, id)
}

fn else_in_use(w: &Write, pick: &Pick, id: Option<String>) -> Result<Pick> {
    let (agent, _) = of_account(&pick.agent);
    let id = match id {
        Some(id) => id,
        None => kept(w, agent)?.uses,
    };
    Ok(Pick { agent: account_key(agent, &id), ..pick.clone() })
}

/// Nothing: the one in use counts.
fn chosen(w: &Write, thing: ThingId, agent: &str) -> Result<Option<String>> {
    if let Some(id) = own(w, thing.0)?.remove(agent) {
        return Ok(Some(id));
    }
    w.thing(thing)?.and_then(|it| it.from).map_or(Ok(None), |from| theirs(w, from, agent))
}

/// What a helper of this one has: that of the turn at work, whatever was pressed since. Else what was chosen, or what ran last.
fn theirs(w: &Write, from: ThingId, agent: &str) -> Result<Option<String>> {
    let all = kept(w, agent)?;
    let there = |key: String| {
        let (of, id) = of_account(&key);
        (of == agent && all.has(id)).then(|| id.to_owned())
    };
    if let Some(id) = w.turn(from)?.and_then(|it| there(it.agent)) {
        return Ok(Some(id));
    }
    let chosen = chosen(w, from, agent)?;
    Ok(chosen.or(w.thing(from)?.and_then(|it| it.account).and_then(there)))
}

/// As the person chose it, without the account. That is not a part of the choice in a session.
pub fn plain(pick: &Pick) -> Pick {
    Pick { agent: of_account(&pick.agent).0.into(), ..pick.clone() }
}

/// A turn begins with this one. The row says which, as soon as there are two.
pub fn begins(w: &Write, it: &mut nova_model::Thing, key: &str) -> Result<()> {
    let one = it.account.is_none() && kept(w, of_account(key).0)?.more.is_empty();
    if !one && it.account.as_deref() != Some(key) {
        it.account = Some(key.into());
    }
    Ok(())
}

/// Only this person may look into it.
fn make(home: &Path) -> std::io::Result<()> {
    let mut all = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut all, 0o700);
    all.recursive(true).create(home)
}

impl Host {
    /// The folder of an account. One that somebody took away is there again, empty: whether anybody is signed in there says
    /// its program, and the talks that were in it are told anew.
    fn home(&self, agent: &str, account: &str) -> PathBuf {
        let home = self.folder.join(account_folder(agent, account));
        if !home.is_dir() {
            _ = make(&home);
        }
        home
    }

    /// What a person calls the agent of this key. One that is not here any more has only its key.
    pub fn label_of(&self, key: &str) -> String {
        let name = of_account(key).0;
        self.agents
            .iter()
            .find(|it| it.name() == name)
            .map_or_else(|| gone(name).unwrap_or(name).into(), |it| it.label())
    }

    /// The agent that a run or a plan names: with its account, when there is one behind the name.
    pub fn agent_of(self: &Arc<Self>, key: &str) -> Option<Arc<dyn Agent>> {
        let (name, account) = of_account(key);
        let first = self.agents.iter().find(|it| it.name() == name)?;
        if account.is_empty() {
            return Some(first.clone());
        }
        let home = self.home(name, account);
        if let Some(it) = crate::lock(&self.accounts).get(key) {
            return Some(it.clone());
        }
        let it = first.at(&home)?;
        // A status request begun before removal must not put the agent back. The next folder supplies login help.
        self.write(Keep::Soon, |w| {
            let all = kept(w, name)?;
            if !all.has(account) && account != all.next() {
                return Ok(None);
            }
            Ok(Some(crate::lock(&self.accounts).entry(key.into()).or_insert(it).clone()))
        })
        .ok()?
    }

    /// Whether this talk may be told to whoever is signed in there now. What was said with one account is told to no other one
    /// before the person says so, and where a program can have several, not knowing is no yes. With it, who is there now.
    pub async fn may_tell(self: &Arc<Self>, thing: ThingId, key: &str, agent: &dyn Agent) -> (May, Option<Who>) {
        let Ok(was) = self.write(Keep::Soon, |w| heard(w, thing, key)) else { return (May::Unknown, None) };
        // It heard nothing of this yet.
        let Some(was) = was else { return (May::Yes, None) };
        if !self.has_several(key) {
            return (May::Single, None);
        }
        let now = self.who_is_in(agent).await;
        let may = match was.who.zip(now).and_then(|(was, now)| now.same(was)) {
            _ if was.lets && was.who == now => May::Yes,
            Some(true) => May::Yes,
            Some(false) => May::Another,
            None => May::Unknown,
        };
        (may, now)
    }

    /// Whether the person can have more than one sign-in there. The first one says so for all of them.
    fn has_several(&self, key: &str) -> bool {
        let first = self.agents.iter().find(|it| it.name() == of_account(key).0);
        first.is_none_or(|it| it.at(Path::new("")).is_some())
    }

    /// Why this talk is not told anew before the person says so, and who is there.
    pub async fn withholds(
        self: &Arc<Self>,
        thing: ThingId,
        key: &str,
        agent: &dyn Agent,
    ) -> Option<(&'static str, Option<Who>)> {
        match self.may_tell(thing, key, agent).await {
            (May::Yes | May::Single, _) => None,
            (May::Another, now) => Some((nova_model::ANOTHER_ACCOUNT, now)),
            (May::Unknown, now) => Some((nova_model::WHICH_ACCOUNT, now)),
        }
    }

    /// A program begins now. Who is signed in is asked beside it, and holds up nobody.
    pub fn who_begins(self: &Arc<Self>, agent: &Arc<dyn Agent>) -> oneshot::Receiver<Option<Who>> {
        let (tell, told) = oneshot::channel();
        let (host, agent) = (self.clone(), agent.clone());
        self.spawn(async move { _ = tell.send(host.who_is_in(&*agent).await) });
        told
    }

    /// That program works with this talk. Whose it is counts only when the same one was there before and after it began, and
    /// until that is known it is nobody's. `goes_on`: with its old session. One that was somebody else's is nobody's alone.
    pub fn talks_as(
        self: &Arc<Self>,
        thing: ThingId,
        key: &str,
        agent: &Arc<dyn Agent>,
        before: oneshot::Receiver<Option<Who>>,
        goes_on: bool,
    ) {
        let new = Heard::by(None);
        let was = self.write(Keep::Soon, |w| {
            let was = heard(w, thing, key)?;
            hears(w, thing, key, Some(&new))?;
            Ok(was)
        });
        let theirs = was.ok().flatten().and_then(|it| it.who).filter(|_| goes_on);
        let (host, key, agent, run) = (self.clone(), key.to_owned(), agent.clone(), new.run);
        self.spawn(async move {
            let Some(before) = before.await.ok().flatten() else { return };
            let who = host.who_is_in(&*agent).await.filter(|it| *it == before);
            let who = who.filter(|it| theirs.is_none_or(|was| it.same(was) == Some(true)));
            _ = host.write(Keep::Soon, |w| {
                // Another program may have it by now.
                if who.is_none() || heard(w, thing, &key)?.is_none_or(|it| it.run != run) {
                    return Ok(());
                }
                hears(w, thing, &key, Some(&Heard { who, ..new }))
            });
        });
    }

    pub async fn who_is_in(self: &Arc<Self>, agent: &dyn Agent) -> Option<Who> {
        let key = self.write(Keep::Disk, |w| {
            if let Some(key) = w.kept(KEY, Uuid::nil())? {
                return Ok(key);
            }
            let key = [Uuid::new_v4(), Uuid::new_v4()];
            w.keep(KEY, Uuid::nil(), Some(&key))?;
            Ok(key)
        });
        let who = agent.who(Key::new(key.ok()?));
        let who = async { tokio::time::timeout(crate::LOOK, who).await };
        self.asking(agent, who).await.ok().flatten()
    }

    /// The same agent with the sign-in that is in use.
    pub fn in_use(self: &Arc<Self>, agent: &Arc<dyn Agent>) -> Arc<dyn Agent> {
        self.agent_of(&self.key_in_use(agent.name())).unwrap_or_else(|| agent.clone())
    }

    /// The name that this sign-in has in its plan.
    pub fn key_in_use(self: &Arc<Self>, name: &str) -> String {
        let uses = self.write(Keep::Soon, |w| Ok(kept(w, name)?.uses)).unwrap_or_default();
        account_key(name, &uses)
    }

    /// Every sign-in of every agent, by the name that runs have for it.
    pub fn sign_ins(self: &Arc<Self>) -> Vec<String> {
        let of = |w: &mut Write| {
            let mut all = vec![];
            for agent in &self.agents {
                all.extend(kept(w, agent.name())?.all().map(|id| account_key(agent.name(), id)));
            }
            Ok(all)
        };
        self.write(Keep::Soon, of).unwrap_or_else(|_| self.agents.iter().map(|it| it.name().into()).collect())
    }

    /// `is` is what was said about the one in use. The others are asked here, each by itself.
    pub async fn with_accounts(self: &Arc<Self>, is: AgentInfo) -> AgentInfo {
        let Some(first) = self.agents.iter().find(|it| it.name() == is.name) else { return is };
        let is = AgentInfo { kept: first.kept().map_or_else(String::new, |it| it.display().to_string()), ..is };
        // One that can have no other says so by giving none.
        if first.at(Path::new("")).is_none() {
            return is;
        }
        let Ok(mut all) = self.write(Keep::Soon, |w| kept(w, &is.name)) else { return is };
        let mut asks = JoinSet::new();
        for id in all.all().filter(|id| is.version.is_some() && *id != all.uses).map(str::to_owned) {
            let (host, key) = (self.clone(), account_key(&is.name, &id));
            asks.spawn(async move {
                let agent = host.agent_of(&key)?;
                let asks = async { tokio::time::timeout(crate::LOOK, agent.signed_in()).await };
                Some((id, host.asking(&*agent, asks).await.ok().flatten()))
            });
        }
        let mut said: Vec<_> = asks.join_all().await.into_iter().flatten().collect();
        said.push((all.uses.clone(), is.signed_in));
        self.came(&is.name, &mut all, &said);
        let one = |id: &str| {
            let help = self.agent_of(&account_key(&is.name, id)).map(|it| it.help()).unwrap_or_default();
            let signed_in = said.iter().find(|it| it.0 == id).and_then(|it| it.1);
            let (sign_in, sign_out) = (help.sign_in.unwrap_or_default(), help.sign_out.unwrap_or_default());
            // The one in use has said where its program is when its name alone would not do.
            let sign_in = if id == all.uses && !is.sign_in.is_empty() { is.sign_in.clone() } else { sign_in };
            Account { id: id.into(), name: all.name(id), signed_in, sign_in, sign_out }
        };
        let next = one(&all.next());
        let accounts = Accounts { all: all.all().map(one).collect(), uses: all.uses.clone(), each: true, next };
        AgentInfo { accounts: Some(accounts), ..is }
    }

    /// The agent whose only account goes with this command. By the command itself: what the person or the program said since
    /// the yes, and a new start of the engine, change nothing about that.
    fn whose_sign_out(&self, command: &str) -> Option<&str> {
        let only = |it: &&Arc<dyn Agent>| it.at(Path::new("")).is_none();
        let its = |it: &&Arc<dyn Agent>| it.help().sign_out.is_some_and(|it| it == command);
        self.agents.iter().filter(only).find(its).map(|it| it.name())
    }

    /// The sign-out that Nova is about to type would take the account away from who began to work since the engine said yes.
    /// Also when nobody can read who works.
    pub fn signs_out_at_work(self: &Arc<Self>, command: &str) -> bool {
        let Some(agent) = self.whose_sign_out(command) else { return false };
        self.write(Keep::Soon, |w| at_work(w, agent)).unwrap_or(true)
    }

    /// That command is over. What began since the yes began with the old account, and what was said since is of that one.
    pub fn signed_out(self: &Arc<Self>, command: &str) {
        let Some(agent) = self.whose_sign_out(command) else { return };
        let mut core = self.core();
        let _ = core.store.write(Keep::Soon, |w| crate::said::is_out(w, agent));
        self.account_done(&mut core, &DoAccount::SignsOut { agent: agent.into() });
    }

    /// Its folder is there before its sign-in begins, and who there is, is looked at anew.
    pub fn account_done(self: &Arc<Self>, core: &mut crate::Core, it: &DoAccount) {
        if let DoAccount::New { agent, account } = it {
            self.home(agent, account);
        }
        if let DoAccount::Remove { agent, account } = it {
            let key = account_key(agent, account);
            crate::lock(&self.accounts).remove(&key);
            core.forget_plan(&key);
        }
        if let DoAccount::SignsOut { agent } = it {
            core.forget_plan(agent);
            core.plans_asked.remove(agent);
            let all: Vec<_> = core.workers.keys().copied().collect();
            for id in all {
                let spoke = core.store.write(Keep::Soon, |w| Ok(w.talk(id, agent)? != (None, 0)));
                // Who never did loses nothing by hearing it, so it hears it as well when that cannot be read.
                if spoke.map_or(true, |(is, _)| is) {
                    self.order(core, id, crate::turn::Order::SignedOut(agent.clone()));
                }
            }
            // One that waits in a new tab has no talk yet.
            if let Some(window) = core.soon.as_ref().filter(|(_, it)| it.pick.agent == *agent).map(|it| it.0) {
                core.not_soon(window);
            }
        }
        // A look that has begun is about the one before.
        core.programs += 1;
        self.forgets();
        core.windows.values_mut().for_each(|w| w.look = None);
    }

    /// Somebody signed in to a new one: the next one is another.
    fn came(self: &Arc<Self>, agent: &str, all: &mut Kept, said: &[(String, Option<bool>)]) {
        let here = |it: &One| it.new && said.iter().any(|(id, is)| *id == it.id && *is == Some(true));
        if !all.more.iter().any(here) {
            return;
        }
        // This very reply offers the next folder. A second press must never reuse a completed sign-in.
        all.more.iter_mut().filter(|it| here(it)).for_each(|it| it.new = false);
        let _ = self.write(Keep::Soon, |w| {
            let mut now = kept(w, agent)?;
            now.more.iter_mut().filter(|it| here(it)).for_each(|it| it.new = false);
            w.keep(ACCOUNTS, id(agent), Some(&now))
        });
    }
}
