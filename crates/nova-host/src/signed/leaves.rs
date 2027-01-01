//! Signs out of agents and of GitHub on this computer, once the person said so on any of theirs. Nova reads and deletes nothing
//! of a sign-in: the command of each maker does that. Whoever works with an account keeps it until that is over.

use super::{kept, outs};
use crate::{Host, LOOK, accounts, decisions, health, updates};
use nova_model::{DoAccount, Ms, OutOf, SignOut, health::Is, of_account};
use nova_store::{Keep, Result, Write, now};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use tokio::{task::spawn_blocking, time::timeout};

const SINCE: &str = "signed in since";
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
/// before that.
pub(crate) fn is_in(w: &mut Write, key: &str, is: bool) -> Result<()> {
    let (id, at) = (health::key(SINCE, key), w.now);
    match w.kept::<Since>(SINCE, id)? {
        Some(had) if had.is == is => Ok(()),
        had => w.keep(SINCE, id, Some(&Since { is, at: had.map_or(0, |_| at) })),
    }
}

/// Somebody signed in to it just now, perhaps in the place of somebody else.
pub(crate) fn came_in(w: &mut Write, key: &str) -> Result<()> {
    let it = Since { is: true, at: w.now };
    w.keep(SINCE, health::key(SINCE, key), Some(&it))
}

/// Whether whoever is in there came after this.
fn came_after(w: &Write, key: &str, at: Ms) -> Result<bool> {
    Ok(w.kept::<Since>(SINCE, health::key(SINCE, key))?.is_some_and(|it| it.is && it.at > at))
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
                OutOf::Account(_) | OutOf::Github
                    if rests.get(&it.of).is_some_and(|(at, until)| *at == it.at && now() < *until) =>
                {
                    Went::Waits
                }
                OutOf::Account(key) => host.leaves_account(key, it).await,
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
