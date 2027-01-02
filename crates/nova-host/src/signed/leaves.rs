//! Signs out of agents and of GitHub on this computer, once the person said so on any of theirs. Nova reads and deletes nothing
//! of a sign-in: the command of each maker does that. Whoever works with an account keeps it until that is over.

use super::{is_later, kept, outs};
use crate::{Host, LOOK, accounts, decisions, health, updates};
use nova_model::{AgentInfo, DoAccount, Ms, OutOf, SignOut, health::Is, of_account, signed_in_to};
use nova_store::{Keep, Result, Write, now};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use tokio::{task::spawn_blocking, time::timeout};

const SINCE: &str = "signed in since";
const PLANS: &str = "signed in to plans since";
/// GitHub among the accounts.
pub(crate) const GITHUB: &str = "github";
/// Each try starts a program, so what failed rests for this long, unless the person says it again.
const RESTS: Ms = 10 * 60_000;

#[derive(Serialize, Deserialize)]
struct Since {
    is: bool,
    at: Ms,
}

/// Whether somebody is signed in to this account, as its program says. Who was in when Nova first looked came at some time
/// before that, and so did who came at a moment that is still to come.
pub(crate) fn is_in(w: &mut Write, key: &str, is: bool) -> Result<()> {
    let (id, at) = (health::key(SINCE, key), w.now);
    match w.kept::<Since>(SINCE, id)? {
        Some(had) if had.is == is && had.at <= at => Ok(()),
        had => w.keep(SINCE, id, Some(&Since { is, at: had.filter(|had| had.is != is).map_or(0, |_| at) })),
    }
}

/// Whether somebody is, as far as anybody said. Nothing was said before the first look.
pub(crate) fn was_in(w: &Write, key: &str) -> Result<bool> {
    Ok(w.kept::<Since>(SINCE, health::key(SINCE, key))?.is_none_or(|it| it.is))
}

/// Somebody signed in to it just now, perhaps in the place of somebody else.
pub(crate) fn came_in(w: &mut Write, key: &str) -> Result<()> {
    let it = Since { is: true, at: w.now };
    w.keep(SINCE, health::key(SINCE, key), Some(&it))
}

/// Whether whoever is in there came after this.
fn came_after(w: &Write, key: &str, at: Ms) -> Result<bool> {
    Ok(w.kept::<Since>(SINCE, health::key(SINCE, key))?.is_some_and(|it| it.is && is_later(w, it.at, at)))
}

/// The plans of others that this agent was signed in to when it was last looked at, and since when.
pub(crate) fn plans(w: &Write, agent: &str) -> Result<BTreeMap<String, Ms>> {
    Ok(w.kept(PLANS, health::key(PLANS, agent))?.unwrap_or_default())
}

/// The same that `is_in` does for an account.
pub(crate) fn plans_in(w: &mut Write, info: &AgentInfo) -> Result<()> {
    // A failed catalog says nothing about sign-ins that were already known. An absent program has none, so record empty.
    if info.catalog_failed || (info.version.is_some() && info.signed_in.is_none() && info.models.is_empty()) {
        return Ok(());
    }
    let id = health::key(PLANS, &info.name);
    let had = w.kept::<BTreeMap<String, Ms>>(PLANS, id)?;
    let known = |at: &Ms| if *at <= w.now { *at } else { 0 };
    let since = |plan: &str| had.as_ref().map_or(0, |had| had.get(plan).map_or(w.now, known));
    let now: BTreeMap<_, _> = signed_in_to(&info.models).map(|it| (it.to_owned(), since(it))).collect();
    if had.as_ref() == Some(&now) { Ok(()) } else { w.keep(PLANS, id, Some(&now)) }
}

/// Somebody signed in to this one just now, perhaps once more.
pub(crate) fn came_in_to(w: &mut Write, agent: &str, plan: &str) -> Result<()> {
    let (mut all, at) = (plans(w, agent)?, w.now);
    all.insert(plan.into(), at);
    w.keep(PLANS, health::key(PLANS, agent), Some(&all))
}

enum Went {
    /// Nobody is in there any more, or only who came later. Or its program is not on this computer.
    Out,
    /// It has no command for that, or is still signed in after it.
    Stays,
    /// Somebody works with it.
    Waits,
    Failed,
}

/// Does what waits, each time that there is news. Nobody says when a session is over, so until then it looks now and then.
pub(crate) async fn leaves(host: Arc<Host>) {
    let mut rests: HashMap<OutOf, (Ms, Ms)> = HashMap::new();
    loop {
        let waits = host.write(Keep::Soon, |w| kept(w)).unwrap_or_default().outs;
        let mut more = false;
        for it in waits.iter().filter(|it| it.on == host.me.id && it.waits()) {
            let went = match &it.of {
                OutOf::Account(_) | OutOf::Plan(..) | OutOf::Github
                    if rests.get(&it.of).is_some_and(|(at, until)| *at == it.at && now() < *until) =>
                {
                    Went::Waits
                }
                OutOf::Account(key) => host.leaves_account(key, it).await,
                OutOf::Plan(agent, plan) => host.leaves_plan(agent, plan, it).await,
                OutOf::Github => host.leaves_github(it).await,
                _ => continue,
            };
            match went {
                Went::Out => host.went(SignOut { done: true, ..it.clone() }),
                Went::Stays => host.went(SignOut { stays: true, ..it.clone() }),
                Went::Waits => more = true,
                Went::Failed => {
                    rests.insert(it.of.clone(), (it.at, now() + RESTS));
                    more = true;
                }
            }
        }
        let news = host.leaving.notified();
        if more {
            _ = timeout(updates::AGAIN, news).await;
        } else {
            news.await;
        }
    }
}

impl Host {
    fn went(self: &Arc<Self>, it: SignOut) {
        let mut core = self.core();
        if let Ok((Some(all), _)) = core.store.write(Keep::Disk, |w| outs(w, self, &[it])) {
            core.say_signed(all);
            // "Everything" can have become a word for one more by now.
            self.leaving.notify_one();
        }
    }

    /// The person can take it back while something else is done.
    fn still_waits(self: &Arc<Self>, it: &SignOut) -> bool {
        self.write(Keep::Soon, |w| Ok(kept(w)?.outs.contains(it))).unwrap_or(false)
    }

    async fn leaves_account(self: &Arc<Self>, key: &str, it: &SignOut) -> Went {
        if !self.sign_ins().iter().any(|it| it == key) {
            return Went::Out;
        }
        let Some(agent) = self.agent_of(key).filter(|it| it.help().sign_out.is_some()) else { return Went::Stays };
        let at_work = || self.write(Keep::Soon, |w| accounts::at_work(w, key)).unwrap_or(true);
        if at_work() {
            return Went::Waits;
        }
        let name = of_account(key).0;
        // A look knows it also of one whose program tells it only in a talk. But it is about the account in use.
        let info = self.look(&*self.in_use(&agent), crate::By::Passing).await;
        if info.version.is_none() {
            return Went::Out;
        }
        let is = if self.key_in_use(name) == key {
            info.signed_in
        } else {
            self.asking(&*agent, async { timeout(LOOK, agent.signed_in()).await }).await.ok().flatten()
        };
        let later = self.write(Keep::Soon, |w| {
            is.map_or(Ok(()), |is| is_in(w, key, is))?;
            came_after(w, key, it.at)
        });
        match later {
            Ok(later) if later || is == Some(false) => return Went::Out,
            Ok(_) => {}
            // The store says nothing now.
            Err(_) => return Went::Waits,
        }
        // No newer program takes its place meanwhile, whoever begins now waits a moment, and the engine does not go away.
        let gate = self.gate(name);
        let _asks = gate.asks.read().await;
        let Ok(_starts) = gate.starts.try_write() else { return Went::Waits };
        let Some(_work) = self.core().working() else { return Went::Waits };
        if at_work() || !self.still_waits(it) {
            return Went::Waits;
        }
        let did = agent.signs_out().await;
        match timeout(LOOK, agent.signed_in()).await.ok().flatten() {
            Some(true) if did => return Went::Stays,
            Some(false) => {}
            _ if did => {}
            _ => return Went::Failed,
        }
        let mut core = self.core();
        _ = core.store.write(Keep::Soon, |w| {
            crate::said::is_out(w, key)?;
            is_in(w, key, false)
        });
        self.account_done(&mut core, &DoAccount::SignsOut { agent: key.into() });
        Went::Out
    }

    async fn leaves_plan(self: &Arc<Self>, name: &str, plan: &str, it: &SignOut) -> Went {
        let Some(agent) = self.agent_of(name) else { return Went::Out };
        // Whichever of them a session works with, its program reads all of its sign-ins.
        let at_work = || self.write(Keep::Soon, |w| accounts::at_work(w, name)).unwrap_or(true);
        if at_work() {
            return Went::Waits;
        }
        let is_in = |info: &AgentInfo| signed_in_to(&info.models).any(|it| it == plan);
        // One that was silent before is asked once more. In passing what it said before that would count, each time.
        let info = self.look(&*agent, crate::By::Nova).await;
        if info.version.is_none() {
            return Went::Out;
        }
        if info.silent() || info.catalog_failed || info.signed_in.is_none() && info.models.is_empty() {
            return Went::Failed;
        }
        if !is_in(&info) {
            return Went::Out;
        }
        match self.write(Keep::Soon, |w| Ok(plans(w, name)?.get(plan).is_some_and(|since| is_later(w, *since, it.at))))
        {
            Ok(true) => return Went::Out,
            Ok(false) => {}
            Err(_) => return Went::Waits,
        }
        let gate = self.gate(name);
        let Ok(_starts) = gate.starts.try_write() else { return Went::Waits };
        let Some(_work) = self.core().working() else { return Went::Waits };
        if at_work() || !self.still_waits(it) {
            return Went::Waits;
        }
        let did = self.asking(&*agent, agent.signs_out_of(plan.into())).await;
        // Not what somebody heard who began to ask before that.
        let info = self.look(&*agent, crate::By::Nova).await;
        if info.silent() || info.catalog_failed || info.signed_in.is_none() && info.models.is_empty() {
            return Went::Failed;
        }
        match did {
            true if is_in(&info) => Went::Stays,
            true => Went::Out,
            false if is_in(&info) => Went::Failed,
            false => Went::Out,
        }
    }

    async fn leaves_github(self: &Arc<Self>, it: &SignOut) -> Went {
        if matches!(self.github().await.is, Is::SignedOut | Is::Missing | Is::Unused) {
            return Went::Out;
        }
        match self.write(Keep::Soon, |w| came_after(w, GITHUB, it.at)) {
            Ok(true) => return Went::Out,
            Ok(false) => {}
            Err(_) => return Went::Waits,
        }
        let Some(_work) = self.core().working() else { return Went::Waits };
        if !self.still_waits(it) {
            return Went::Waits;
        }
        let sources = crate::lock(&self.control.sources).clone();
        let did = spawn_blocking(move || sources.iter().find_map(|it| it.signs_out())).await;
        match did.ok().flatten().map(|it| it.is) {
            Some(Is::SignedOut) => {
                _ = self.write(Keep::Soon, |w| {
                    is_in(w, GITHUB, false)?;
                    decisions::has_left(w, GITHUB)
                });
                Went::Out
            }
            Some(Is::Good) => Went::Stays,
            _ => Went::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const HOUR: Ms = 3_600_000;

    #[test]
    fn a_failed_model_check_preserves_signed_plans() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = nova_store::Store::open(&folder.path().join("nova.db")).unwrap();
        store
            .write(Keep::Soon, |w| {
                let mut info = AgentInfo {
                    name: "omp".into(),
                    version: Some("1".into()),
                    signed_in: Some(true),
                    models: vec![nova_model::ModelInfo {
                        id: "anthropic/opus".into(),
                        label: "Opus".into(),
                        efforts: vec![],
                        usual: None,
                        is: None,
                    }],
                    ..AgentInfo::default()
                };
                plans_in(w, &info)?;
                let before = plans(w, "omp")?;
                info.models.clear();
                info.signed_in = None;
                plans_in(w, &info)?;
                assert_eq!(plans(w, "omp")?, before);
                info.catalog_failed = true;
                plans_in(w, &info)?;
                assert_eq!(plans(w, "omp")?, before);
                info.catalog_failed = false;
                info.signed_in = Some(false);
                plans_in(w, &info)?;
                assert!(plans(w, "omp")?.is_empty());
                Ok(())
            })
            .unwrap();
    }

    /// The clock was a day ahead and was put right. The day after that moment is over, and still nobody knows when it was.
    #[test]
    fn a_moment_that_was_still_to_come_at_a_look_never_counts_as_later() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = nova_store::Store::open(&folder.path().join("nova.db")).unwrap();
        let info = || AgentInfo {
            name: "omp".into(),
            models: vec![nova_model::ModelInfo {
                id: "anthropic/opus".into(),
                label: "Opus".into(),
                efforts: vec![],
                usual: None,
                is: None,
            }],
            ..AgentInfo::default()
        };
        let does = |w: &mut Write| -> Result<()> {
            let now = w.now;
            is_in(w, "one", false)?;
            plans_in(w, &AgentInfo { name: "omp".into(), ..AgentInfo::default() })?;
            w.now = now + 24 * HOUR;
            is_in(w, "one", true)?;
            plans_in(w, &info())?;
            w.now = now;
            is_in(w, "one", true)?;
            plans_in(w, &info())?;
            w.now = now + 48 * HOUR;
            let said = now + HOUR;
            assert!(!came_after(w, "one", said)?);
            assert!(plans(w, "omp")?["anthropic"] <= said);
            // With the clock right it is as ever.
            is_in(w, "one", false)?;
            is_in(w, "one", true)?;
            assert!(came_after(w, "one", said)?);
            Ok(())
        };
        store.write(Keep::Soon, does).unwrap();
    }
}
