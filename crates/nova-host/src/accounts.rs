//! Several sign-ins of the person at one agent. The first is where its program has it anyway, and Nova leaves that alone. Each
//! other one is a folder of Nova that the maker's program is pointed to, and only that program ever reads or writes there.
//!
//! Every run asks here which one it has, and keeps it to its end. Only a press of the person changes which one that is: not a
//! limit, not a sign-in that is over, not a folder that is gone.

use crate::{Host, decisions::clean, signed, tools::refuse};
use nova_agents::{Agent, Key};
use nova_model::health::{Span, Who};
use nova_model::{
    ACCOUNT_LETTERS, Account, Accounts, AgentInfo, Body, DoAccount, Item, KEPT_ACCOUNT, Kind, NoCode, OutOf, Pick,
    Stage, Thing, ThingId, account_folder, account_key, gone, of_account, unnamed,
};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::{sync::oneshot, task::JoinSet};
use uuid::Uuid;

const ACCOUNTS: &str = "accounts";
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
    /// The program that has it now works with the sign-in of this one, who can be another than the one whose talk it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    with: Option<Who>,
}

impl Heard {
    pub fn by(who: Option<Who>) -> Self {
        Self { run: Uuid::new_v4(), who, lets: false, with: None }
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

/// Another talk begins with all that was said in this one, so the same one has heard it.
pub fn heard_too(w: &mut Write, from: ThingId, to: ThingId, key: &str) -> Result<()> {
    had(w, from, key)?;
    match heard(w, from, key)? {
        Some(it) => hears(w, to, key, Some(&it)),
        None => Ok(()),
    }
}

/// What the store keeps of one agent. Nobody who has one sign-in has any of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// How the person calls the first one.
    first: String,
    more: Vec<One>,
    uses: String,
    /// The highest number that was ever given: a folder never becomes that of another one.
    last: u32,
    /// Who goes on each time its plan is used up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    then: Option<Pick>,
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

/// Who goes on by itself when the plan of this one is used up.
pub fn then(w: &Write, agent: &str) -> Result<Option<Pick>> {
    Ok(kept(w, agent)?.then)
}

/// A turn runs with this account or is about to, or something that such a turn left behind.
pub fn at_work(w: &Write, key: &str) -> Result<bool> {
    if w.running_with(key)? {
        return Ok(true);
    }
    let agent = of_account(key).0;
    // What has no turn yet gets the account that is in use, or that of whoever started it.
    let gets = |id: ThingId, it: &Pick| -> Result<bool> { Ok(it.agent == agent && resolve(w, id, it)?.agent == key) };
    // Between two turns of a goal Nova runs its command, and nobody is busy.
    let goes_on = |it: &Thing| it.goal.as_ref().is_some_and(|goal| goal.is == Stage::Works);
    for it in w.copied()?.into_iter().filter(goes_on) {
        if let Kind::Thread { pick: Some(pick) } = &it.kind
            && gets(it.id, pick)?
        {
            return Ok(true);
        }
    }
    for id in w.busy()? {
        let Some(it) = w.thing(id)?.filter(|it| it.busy() || it.background.is_some()) else { continue };
        let chosen = if let Kind::Thread { pick } = &it.kind { pick.clone() } else { None };
        let left =
            it.background.is_some() && it.answers.as_ref().or(chosen.as_ref()).is_some_and(|it| it.agent == agent);
        if left && it.account.as_deref().unwrap_or(agent) == key {
            return Ok(true);
        }
        if !it.busy() {
            continue;
        }
        // What was just sent has no turn yet.
        let comes = |it: Item| if let Body::Said(said) = it.body { Some(said) } else { None };
        for said in w.unfinished(id)?.into_iter().filter_map(comes) {
            if let Some(pick) = said.pick.as_ref().or(chosen.as_ref())
                && gets(id, pick)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// What the person does with one.
pub fn perform(w: &mut Write, it: &DoAccount) -> Result<crate::acts::Then> {
    if let DoAccount::Then { agent, to } = it {
        if to.as_ref().is_some_and(|to| of_account(&to.agent).0 == agent) {
            return refuse(NoCode::Invalid, "Choose another agent.");
        }
        let mut all = kept(w, agent)?;
        all.then.clone_from(to);
        w.keep(ACCOUNTS, id(agent), Some(&all))?;
        return Ok(None);
    }
    let (DoAccount::New { agent, account }
    | DoAccount::Name { agent, account, .. }
    | DoAccount::Use { agent, account }
    | DoAccount::Remove { agent, account }) = it
    else {
        if at_work(w, it.agent())? {
            return refuse(NoCode::Late, KEPT_ACCOUNT);
        }
        crate::said::is_out(w, it.agent())?;
        return Ok(None);
    };
    let mut all = kept(w, agent)?;
    if !matches!(it, DoAccount::New { .. }) && !all.has(account) {
        return refuse(NoCode::Missing, "This account no longer exists.");
    }
    match it {
        // Pressed twice, or in two windows: it is one.
        DoAccount::New { .. } if all.has(account) => return Ok(None),
        DoAccount::New { .. } => {
            if *account != all.next() {
                return refuse(NoCode::Late, "The account changed in the meantime. Try again.");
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
            return refuse(NoCode::Invalid, "The first account can't be removed. Sign out of it instead.");
        }
        DoAccount::Remove { .. } if all.uses == *account => {
            return refuse(NoCode::Invalid, "This account is in use. Switch to another one first.");
        }
        DoAccount::Remove { .. } if w.running_with(&account_key(agent, account))? => {
            return refuse(
                NoCode::Late,
                "An agent is still using this account. Wait for it to finish, then try again.",
            );
        }
        DoAccount::Remove { .. } => all.more.retain(|it| it.id != *account),
        DoAccount::Then { .. } | DoAccount::SignsOut { .. } => {}
    }
    w.keep(ACCOUNTS, id(agent), Some(&all))?;
    Ok(None)
}

/// With which sign-in this session runs next. A helper has that of whoever started it.
pub fn resolve(w: &Write, thing: ThingId, pick: &Pick) -> Result<Pick> {
    let (agent, _) = of_account(&pick.agent);
    let all = kept(w, agent)?;
    let from = w.thing(thing)?.and_then(|it| it.from);
    let theirs = match from {
        // While it works it has the one of its turn, whatever was pressed since.
        Some(from) => w.turn(from)?.map(|it| it.agent).or(w.thing(from)?.and_then(|it| it.account)),
        None => None,
    };
    let theirs = theirs.as_deref().map(of_account).filter(|(of, id)| *of == agent && all.has(id)).map(|(_, id)| id);
    Ok(Pick { agent: account_key(agent, theirs.unwrap_or(&all.uses)), ..pick.clone() })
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
        self.core().early.insert(run, None);
        self.spawn(async move {
            let before = before.await.ok().flatten();
            let programs = host.core().changes(&key);
            let now = if before.is_some() { host.who_is_in(&*agent).await } else { None };
            if host.core().changes(&key) != programs {
                // Somebody signed in or out meanwhile, and this can be about the one before.
                host.spawn(host.clone().finds_who(key.clone()));
            } else if now.is_some() {
                host.is_in(&key, now);
            } else {
                host.core().plan_of_no_name(&key);
            }
            let with = now.filter(|_| now == before);
            let who = with.filter(|it| theirs.is_none_or(|was| it.same(was) == Some(true)));
            if with.is_some() {
                _ = host.write(Keep::Soon, |w| {
                    // Another program may have it by now.
                    if heard(w, thing, &key)?.is_none_or(|it| it.run != run) {
                        return Ok(());
                    }
                    hears(w, thing, &key, Some(&Heard { who, with, ..new }))
                });
            }
            let said = host.core().early.remove(&run).flatten();
            if let Some((spans, plan)) = said {
                host.says_used(thing, &key, spans, plan);
            }
        });
    }

    /// This talk says what is used of the plan. It counts when its program works with the sign-in of who is in now, or when
    /// neither of them has a name. Else it can mean anybody, so that is asked. What comes before it is known waits for that.
    pub(crate) fn says_used(self: &Arc<Self>, thing: ThingId, key: &str, spans: Vec<Span>, plan: String) {
        let its = self.write(Keep::Soon, |w| heard(w, thing, key)).ok().flatten();
        let mut core = self.core();
        if let Some(waits) = its.as_ref().and_then(|it| core.early.get_mut(&it.run)) {
            *waits = Some((spans, plan));
            return;
        }
        let of = match (its.and_then(|it| it.with), core.plan_of(key)) {
            (Some(its), Some(now)) if its.is(now) => now.mark,
            (None, None) => None,
            _ => {
                drop(core);
                return self.plan_soon(key);
            }
        };
        core.used(key, spans, plan, of);
    }

    /// The program of this talk began with the sign-in of somebody who is not in there any more. Not so when nobody can tell.
    pub(crate) fn works_as_another(self: &Arc<Self>, thing: ThingId, key: &str) -> bool {
        let its = self.write(Keep::Soon, |w| heard(w, thing, key)).ok().flatten().and_then(|it| it.with);
        its.zip(self.core().plan_of(key)).is_some_and(|(its, now)| its.same(now) == Some(false))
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

    /// What the command of a maker signs out of on this computer. Not each has one.
    pub fn can_leave(&self, w: &Write) -> Result<Vec<OutOf>> {
        let mut all = vec![OutOf::Github];
        for agent in self.agents.iter().filter(|it| it.help().sign_out.is_some()) {
            let key = |id| OutOf::Account(account_key(agent.name(), id));
            all.extend(kept(w, agent.name())?.all().map(key));
        }
        for agent in self.agents.iter().filter(|it| it.help().no_model) {
            let plan = |it| OutOf::Plan(agent.name().into(), it);
            all.extend(signed::plans(w, agent.name())?.into_keys().map(plan));
        }
        Ok(all)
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
        let Ok(mut all) = self.write(Keep::Soon, |w| kept(w, &is.name)) else { return is };
        let is = AgentInfo { then: all.then.clone(), ..is };
        // One that can have no other says so by giving none.
        if first.at(Path::new("")).is_none() {
            return is;
        }
        let programs = self.core().changes(&is.name);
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
        {
            let mut core = self.core();
            // Who signed in while this was asked has numbers of their own by now.
            let now = said.iter().filter(|_| core.changes(&is.name) == programs);
            let now: Vec<_> = now.filter_map(|it| Some((account_key(&is.name, &it.0), it.1?))).collect();
            now.iter().filter(|it| !it.1).for_each(|(key, _)| core.plan_of_nobody(key));
            _ = core.store.write(Keep::Soon, |w| now.iter().try_for_each(|(key, is)| signed::is_in(w, key, *is)));
        }
        self.came(&is.name, &mut all, &said);
        let one = |id: &str| {
            let help = self.agent_of(&account_key(&is.name, id)).map(|it| it.help()).unwrap_or_default();
            let signed_in = said.iter().find(|it| it.0 == id).and_then(|it| it.1);
            let (sign_in, sign_out) = (help.sign_in.unwrap_or_default(), help.sign_out.unwrap_or_default());
            // The one in use has said where its program is when its name alone would not do.
            let sign_in = if id == all.uses && !is.sign_in.is_empty() { is.sign_in.clone() } else { sign_in };
            Account { id: id.into(), name: all.name(id), signed_in, sign_in, sign_out }
        };
        let accounts = Accounts { all: all.all().map(one).collect(), uses: all.uses.clone(), next: one(&all.next()) };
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
        let _ = core.store.write(Keep::Soon, |w| {
            crate::said::is_out(w, agent)?;
            signed::is_in(w, agent, false)
        });
        self.account_done(&mut core, &DoAccount::SignsOut { agent: agent.into() });
    }

    /// The sign-in that goes with this command. Where the name of its program alone would not do, the last look said the command.
    fn whose_sign_in(self: &Arc<Self>, command: &str) -> Option<String> {
        let looked = |key: &str| {
            let name = of_account(key).0;
            let said = crate::lock(&self.lately).get(name).and_then(|it| Some(it.info.as_ref()?.sign_in.clone()));
            said.filter(|_| self.key_in_use(name) == key)
        };
        // One that works with the plans of several makers hears with one more word which of them it is.
        let is = |it: Option<String>| {
            let more = it.as_deref().filter(|it| !it.is_empty()).and_then(|it| command.strip_prefix(it));
            more.is_some_and(|it| it.is_empty() || it.starts_with(' '))
        };
        let has = |key: &String| is(self.agent_of(key).and_then(|it| it.help().sign_in)) || is(looked(key));
        self.sign_ins().into_iter().find(has)
    }

    /// That command is over, and whoever is in there now wants to see what is used of their own plan. Only who is known to be the same
    /// as before keeps the rest: the limit, and the programs that began with that account.
    pub fn signed_in(self: &Arc<Self>, command: &str, completed: bool) {
        if completed && self.control.signs_in(command) {
            _ = self.write(Keep::Soon, |w| signed::came_in(w, signed::GITHUB));
        }
        let Some(key) = self.whose_sign_in(command) else { return };
        let was = {
            let mut core = self.core();
            // A question that has begun can still be answered about the one before.
            core.changed(&key);
            // Also the same one as before: what was said before this moment is not about them.
            if completed {
                _ = core.store.write(Keep::Soon, |w| {
                    signed::came_in(w, &key)?;
                    let help = self.agent_of(&key).map(|it| it.help());
                    let plan = help
                        .filter(|it| it.no_model)
                        .and_then(|help| {
                            command.strip_prefix(help.sign_in.as_deref()?).filter(|it| it.starts_with(' '))
                        })
                        .map(str::trim)
                        .filter(|it| !it.is_empty() && !it.contains(' '));
                    plan.map_or(Ok(()), |plan| signed::came_in_to(w, &key, plan))
                });
            }
            core.plan_of(&key)
        };
        let host = self.clone();
        self.spawn(async move {
            let hears = |core: &mut crate::Core, who: Option<Who>| {
                // Not by who is known now: a talk that began meanwhile has perhaps found the new one already.
                let same = who.zip(was).is_some_and(|(who, was)| was.same(who) == Some(true));
                if !same {
                    host.another_is_in(core, &key);
                    // Even without a terminal exit code, a newly signed-in or changed account proves a fresh login.
                    if who.is_some() {
                        _ = core.store.write(Keep::Soon, |w| signed::came_in(w, &key));
                    }
                }
                match who {
                    Some(who) => _ = core.plan_is_of(&key, who),
                    None => core.plan_of_no_name(&key),
                }
                core.plans_asked.remove(&key);
                true
            };
            host.told_who(&key, hears).await;
        });
    }

    /// Whoever was in there is not any more. What is used of their plan is not said, their limit holds up nobody, and no program that
    /// began with them has the next message.
    fn another_is_in(self: &Arc<Self>, core: &mut crate::Core, key: &str) {
        core.forget_plan(key);
        *core.others.entry(key.into()).or_default() += 1;
        // One whose first program only begins has no talk yet, and that program has perhaps read the old sign-in already. So all hear it.
        let all: Vec<_> = core.workers.keys().copied().collect();
        for id in all {
            self.order(core, id, crate::turn::Order::SignedOut(key.into()));
        }
        // Whoever waits at that limit goes on now, and not with a program of the one before.
        self.swarm.another_account(key);
        // Nor does a program begin ahead of a message with the sign-in of the one before.
        let name = of_account(key).0;
        if let Some(window) = core.soon.as_ref().filter(|(_, it)| it.pick.agent == name).map(|it| it.0) {
            core.not_soon(window);
        }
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
        if let DoAccount::Then { .. } = it {
            self.swarm.looks();
        }
        if let DoAccount::SignsOut { agent } = it {
            self.another_is_in(core, agent);
        }
        // What waits for the plan of one may be for another one now.
        self.swarm.moves.notify_one();
        // A look that has begun is about the one before.
        core.changed(it.agent());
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
