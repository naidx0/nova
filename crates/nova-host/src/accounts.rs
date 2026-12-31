//! Several sign-ins of the person at one agent. The first is where its program has it anyway, and Nova leaves that alone. Each
//! other one is a folder of Nova that the maker's program is pointed to, and only that program ever reads or writes there.
//!
//! Every run asks here which one it has, and keeps it to its end. Only a press of the person changes which one that is: not a
//! limit, not a sign-in that is over, not a folder that is gone.

use crate::{
    Host,
    decisions::{self, clean},
    tools::refuse,
};
use nova_agents::{Agent, Key};
use nova_model::health::Who;
use nova_model::{
    ACCOUNT_LETTERS, Account, Accounts, AgentInfo, Body, DoAccount, Item, KEEPS_ACCOUNT, Kind, NoCode, Pick, Stage,
    Thing, ThingId, account_folder, account_key, gone, of_account, unnamed,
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
/// Whose the sessions of a sign-in are, as such numbers.
const WHOSE: &str = "accounts-whose";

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

/// What the store keeps of one agent. Nobody who has one sign-in has any of it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// How the person calls the first one.
    first: String,
    more: Vec<One>,
    uses: String,
    /// The highest number that was ever given: a folder never becomes that of another one.
    last: u32,
    /// The person said that the old sessions of these go on with this account, and with no other one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    switched: Vec<(String, Who)>,
}

/// Whether the person said yes to the one that is there. Where nobody can tell, they did not.
fn is_for(yes: Option<Who>, now: Option<Who>) -> bool {
    yes.zip(now).is_some_and(|(yes, now)| yes == now || yes.same(now) == Some(true))
}

/// Whose sessions those of a sign-in are, and who else was there when the person was asked last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Whose {
    theirs: Option<Who>,
    asked: Option<Who>,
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
||||||| e0b68fc501
        DoAccount::Remove { .. } => all.more.retain(|it| it.id != *account),
=======
        DoAccount::Remove { .. } => {
            all.more.retain(|it| it.id != *account);
            all.switched.retain(|it| it.0 != *account);
            w.keep::<Whose>(WHOSE, id(&account_key(agent, account)), None)?;
        }
>>>>>>> as-it-was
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

/// With which other account the person let the old sessions of this sign-in go on.
fn went_on(w: &Write, key: &str) -> Result<Option<Who>> {
    let (agent, account) = of_account(key);
    Ok(kept(w, agent)?.switched.into_iter().find(|it| it.0 == account).map(|it| it.1))
}

/// Whether they let them go on with this one.
pub fn goes_on(w: &Write, key: &str, now: Option<Who>) -> Result<bool> {
    Ok(is_for(went_on(w, key)?, now))
}

/// Its program did not go on with an old session of this one, so whoever is there is another one.
pub fn refused(w: &mut Write, key: &str, who: Option<Who>) -> Result<()> {
    let before = w.kept::<Whose>(WHOSE, id(key))?.unwrap_or_default();
    let theirs = before.theirs.filter(|it| who.and_then(|who| it.same(who)) == Some(false));
    w.keep(WHOSE, id(key), Some(&Whose { theirs, asked: who }))
}

/// The answer to that. `waits`: the sessions that wait for it. Of an account that nobody can name it is a yes for those alone, and
/// each is told anew once.
pub fn lets_go_on(w: &mut Write, key: &str, who: Option<Who>, waits: &[ThingId]) -> Result<()> {
    if who.is_some() {
        return went_on_with(w, key, who);
    }
    for thing in waits {
        w.set_talk(*thing, key, None, 0)?;
        hears(w, *thing, key, Some(&Heard::lets(None)))?;
    }
    Ok(())
}

/// They take it back.
pub fn stays(w: &mut Write, key: &str, who: Option<Who>, waits: &[ThingId]) -> Result<()> {
    if who.is_some() {
        return went_on_with(w, key, None);
    }
    waits.iter().try_for_each(|thing| hears(w, *thing, key, Some(&Heard::by(None))))
}

fn went_on_with(w: &mut Write, key: &str, yes: Option<Who>) -> Result<()> {
    let (agent, account) = of_account(key);
    let mut all = kept(w, agent)?;
    all.switched.retain(|it| it.0 != account);
    all.switched.extend(yes.map(|who| (account.to_owned(), who)));
    w.keep(ACCOUNTS, id(agent), Some(&all))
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
        let goes_on = self.write(Keep::Soon, |w| goes_on(w, key, now)).unwrap_or_default();
        let may = match was.who.zip(now).and_then(|(was, now)| now.same(was)) {
            _ if goes_on || was.lets && was.who == now => May::Yes,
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
            (May::Another, now) => Some((nova_model::OTHER_ACCOUNT, now)),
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

    /// Whether the person let the old sessions of this one go on with whoever is signed in there now. `None`: they were never
    /// asked, or said no.
    pub async fn may_go_on(self: &Arc<Self>, key: &str, agent: &dyn Agent) -> Option<bool> {
        let yes = self.write(Keep::Soon, |w| went_on(w, key)).ok().flatten()?;
        Some(is_for(Some(yes), self.who_is_in(agent).await))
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

    /// `is` is what was said about the one of this key, which was in use then. The others are asked here, each by itself.
    pub async fn with_accounts(self: &Arc<Self>, is: AgentInfo, key: &str) -> AgentInfo {
        let Some(first) = self.agents.iter().find(|it| it.name() == is.name) else { return is };
        let is = AgentInfo { kept: first.kept().map_or_else(String::new, |it| it.display().to_string()), ..is };
        // One that can have no other says so by giving none.
        if first.at(Path::new("")).is_none() {
            return is;
        }
        _ = self.knows_who(key, is.who).await;
        let looked = of_account(key).1;
        let Ok(mut all) = self.write(Keep::Soon, |w| kept(w, &is.name)) else { return is };
        let (mut asks, several) = (JoinSet::new(), !all.more.is_empty());
        for id in all.all().filter(|_| is.version.is_some() && several).map(str::to_owned) {
            let (host, key) = (self.clone(), account_key(&is.name, &id));
            // It was asked that already.
            let known = (id == looked).then_some(is.signed_in);
            let before = is.who.filter(|_| known.is_some());
            asks.spawn(async move {
                let agent = host.agent_of(&key)?;
                let signed_in = async { if known.is_some() { None } else { agent.signed_in().await } };
                let who = async { if before.is_some() { before } else { agent.who(Key::passing()).await } };
                // That one of them is slow says nothing about the other.
                let signed_in = async { tokio::time::timeout(crate::LOOK, signed_in).await.unwrap_or_default() };
                let who = async { tokio::time::timeout(crate::LOOK, who).await.unwrap_or_default() };
                let (signed_in, who) = host.asking(&*agent, async { tokio::join!(signed_in, who) }).await;
                Some((id, known.unwrap_or(signed_in), who))
            });
        }
        let asked = asks.join_all().await.into_iter().flatten();
        let (whose, mut said): (Vec<_>, Vec<_>) = asked.map(|(id, is, who)| ((id.clone(), who), (id, is))).unzip();
        if !several {
            said.push((looked.into(), is.signed_in));
        }
        for (id, who) in whose.iter().filter(|it| it.0 != looked) {
            _ = self.knows_who(&account_key(&is.name, id), *who).await;
        }
        let same = |id: &str| {
            let who = |id: &str| whose.iter().find(|it| it.0 == id)?.1;
            let its = who(id)?;
            let mut before = all.all().take_while(|it| *it != id);
            before.find(|it| who(it).and_then(|who| who.same(its)) == Some(true)).map(str::to_owned)
        };
        let same: Vec<_> = all.all().map(same).collect();
        self.came(&is.name, &mut all, &said);
        let one = |id: &str| {
            let same = all.all().position(|it| it == id).and_then(|at| same.get(at).cloned().flatten());
            let help = self.agent_of(&account_key(&is.name, id)).map(|it| it.help()).unwrap_or_default();
            let signed_in = said.iter().find(|it| it.0 == id).and_then(|it| it.1);
            let unsaid = signed_in == Some(true) && !whose.iter().any(|it| it.0 == id && it.1.is_some());
            let (sign_in, sign_out) = (help.sign_in.unwrap_or_default(), help.sign_out.unwrap_or_default());
            // The one that was looked at has said where its program is when its name alone would not do.
            let sign_in = if id == looked && !is.sign_in.is_empty() { is.sign_in.clone() } else { sign_in };
            Account { id: id.into(), name: all.name(id), signed_in, sign_in, sign_out, same, unsaid }
        };
        let accounts = Accounts { all: all.all().map(one).collect(), uses: all.uses.clone(), next: one(&all.next()) };
        AgentInfo { accounts: Some(accounts), ..is }
    }

<<<<<<< the-base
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

||||||| e0b68fc501
=======
    /// Whether the version that is here stops before an old session goes on with another account, and goes on when it is told to.
    pub fn stops_another(&self, agent: &dyn Agent) -> bool {
        let version = crate::lock(&self.versions).get(agent.name()).cloned().unwrap_or_default();
        agent.stops_another().is_some_and(|least| version == least || nova_agents::updates::later(&version, least))
    }

    /// Who that is, as the store has it. Its program is asked again only when somebody else is there than the last time.
    async fn known_as(self: &Arc<Self>, key: &str, agent: &dyn Agent, who: Who) -> Option<Who> {
        let known = crate::lock(&self.whose).get(key).filter(|it| it.0 == who).map(|it| it.1);
        if known.is_some() {
            return known;
        }
        let now = self.who_is_in(agent).await?;
        // Somebody else may have signed in between the two.
        let again = async { tokio::time::timeout(crate::LOOK, agent.who(Key::passing())).await };
        if self.asking(agent, again).await.ok().flatten() != Some(who) {
            return None;
        }
        crate::lock(&self.whose).insert(key.into(), (who, now));
        Some(now)
    }

    /// Its program says who is signed in there. True: that is another one than before, and the person is being asked whether
    /// the old sessions go on with them. They are asked once, and only of a program that would stop there.
    pub async fn knows_who(self: &Arc<Self>, key: &str, who: Option<Who>) -> Result<bool> {
        let Some((agent, who)) = self.agent_of(key).filter(|it| self.stops_another(&**it)).zip(who) else {
            return Ok(false);
        };
        let Some(now) = self.known_as(key, &*agent, who).await else { return Ok(false) };
        let sign_in = agent.help().sign_in;
        self.write(Keep::Soon, |w| {
            let before = w.kept::<Whose>(WHOSE, id(key))?.unwrap_or_default();
            let is = |it: Option<Who>| it.is_some_and(|it| it.same(now) != Some(false));
            let asks = decisions::asks_about(w, key)?;
            let theirs = Whose { theirs: Some(now), asked: None };
            let (after, open) = if is(before.theirs) {
                (theirs, false)
            } else if goes_on(w, key, Some(now))? {
                // They can still take that back.
                (before, false)
            } else if asks.is_some_and(|it| it.is_none() || is(it)) {
                (before, true)
            } else if is(before.asked) {
                // They left it, and each old session asks by itself.
                (before, false)
            } else if before.theirs.is_none() || !w.any_talk(key)? {
                (theirs, false)
            } else {
                decisions::other_account(w, key, &agent.label(), sign_in, None, Some(now))?;
                (Whose { asked: Some(now), ..before }, true)
            };
            if after != before {
                w.keep(WHOSE, id(key), Some(&after))?;
            }
            if asks.is_some() && !open {
                decisions::same_again(w, key)?;
            }
            Ok(open)
        })
    }

>>>>>>> as-it-was
    /// Its folder is there before its sign-in begins, and who there is, is looked at anew.
    pub fn account_done(self: &Arc<Self>, core: &mut crate::Core, it: &DoAccount) {
        if let DoAccount::New { agent, account } = it {
            self.home(agent, account);
        }
        if let DoAccount::Remove { agent, account } = it {
            let key = account_key(agent, account);
            crate::lock(&self.accounts).remove(&key);
            crate::lock(&self.whose).remove(&key);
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
