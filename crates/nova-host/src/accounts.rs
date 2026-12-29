//! Several sign-ins of the person at one agent. The first is where its program has it anyway, and Nova leaves that alone. Each
//! other one is a folder of Nova that the maker's program is pointed to, and only that program ever reads or writes there.
//!
//! Every run asks here which one it has, and keeps it to its end. Only a press of the person changes which one that is: not a
//! limit, not a sign-in that is over, not a folder that is gone.

use crate::{Host, decisions::clean, tools::refuse};
use nova_agents::Agent;
use nova_model::{
    ACCOUNT_LETTERS, Account, Accounts, AgentInfo, DoAccount, NoCode, Pick, ThingId, account_folder, account_key, gone,
    of_account, unnamed,
};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::task::JoinSet;
use uuid::Uuid;

const ACCOUNTS: &str = "accounts";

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

/// What the person does with one.
pub fn perform(w: &mut Write, it: &DoAccount) -> Result<crate::acts::Then> {
    let (DoAccount::New { agent, account }
    | DoAccount::Name { agent, account, .. }
    | DoAccount::Use { agent, account }
    | DoAccount::Remove { agent, account }) = it;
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
        DoAccount::Remove { .. } => all.more.retain(|it| it.id != *account),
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
pub fn begins(w: &mut Write, thing: ThingId, key: &str) -> Result<()> {
    let Some(it) = w.thing(thing)? else { return Ok(()) };
    let one = it.account.is_none() && kept(w, of_account(key).0)?.more.is_empty();
    if !one && it.account.as_deref() != Some(key) {
        w.change_thing(thing, |it| it.account = Some(key.into()))?;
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
                let _looks = host.looks.read().await;
                let _stays = host.swaps.read().await;
                Some((id, tokio::time::timeout(crate::LOOK, agent.signed_in()).await.ok().flatten()))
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
        let accounts = Accounts { all: all.all().map(one).collect(), uses: all.uses.clone(), next: one(&all.next()) };
        AgentInfo { accounts: Some(accounts), ..is }
    }

    /// Its folder is there before its sign-in begins, and who there is, is looked at anew.
    pub fn account_done(&self, core: &mut crate::Core, it: &DoAccount) {
        if let DoAccount::New { agent, account } = it {
            self.home(agent, account);
        }
        if let DoAccount::Remove { agent, account } = it {
            let key = account_key(agent, account);
            crate::lock(&self.accounts).remove(&key);
            core.forget_plan(&key);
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
