//! Where the person is signed in on this computer. Its windows know that, for the browser is in them: each says what it saw. Here
//! that is put together and kept, so that the other computers of the person hear it also when no window is open.
//!
//! And what they signed out of, here or on another computer. Each keeps all of it for whom it is for, and what Nova itself has
//! the key to ends here at once.

mod leaves;

pub(crate) use leaves::{GITHUB, came_in, came_in_to, is_in, leaves, plans, plans_in, was_in};

use crate::{Core, Host, failed, servers};
use nova_model::{
    Down, Ms, No, OutOf, SignOut, Signed, SignedSite,
    signed::{FORGETS, MOST},
};
use nova_store::{Keep, Write};
use std::{cmp::Reverse, collections::BTreeMap, sync::Arc};
use uuid::Uuid;

const SIGNED: &str = "signed";

pub fn kept(w: &Write) -> nova_store::Result<Signed> {
    Ok(w.kept(SIGNED, Uuid::nil())?.unwrap_or_default())
}

/// Whether somebody who came at this moment came later than the person signed out. A moment that is still to come was written
/// down while the clock was wrong, so nobody knows when it was, and then the word of the person counts.
pub(crate) fn is_later(w: &Write, since: Ms, at: Ms) -> bool {
    since > at && since <= w.now
}

/// What a window says, put to what is known. Of two that say something else of one site the one counts that is so since later.
fn joined(had: &[SignedSite], new: Vec<SignedSite>, now: Ms) -> Vec<SignedSite> {
    let mut all: BTreeMap<_, _> = had.iter().map(|it| (it.site.clone(), it.clone())).collect();
    for it in new.into_iter().filter_map(SignedSite::plain) {
        let it = SignedSite { at: it.at.min(now), ..it };
        // A time that is still to come was written down while the clock was wrong.
        if all.get(&it.site).is_none_or(|had| had.at <= it.at || had.at > now) {
            all.insert(it.site.clone(), it);
        }
    }
    let mut all: Vec<_> = all.into_values().filter(|it| it.on || now - it.at < FORGETS).collect();
    if all.len() > MOST {
        all.sort_by_key(|it| Reverse(it.at));
        all.truncate(MOST);
        all.sort_by(|a, b| a.site.cmp(&b.site));
    }
    all
}

/// What the person signed out of, put to what is known, and done as far as Nova itself has the key to it. All of it when that
/// is news.
pub fn outs(w: &mut Write, host: &Host, new: &[SignOut]) -> nova_store::Result<Option<Signed>> {
    let (mut it, here) = (kept(w)?, host.me.id);
    let mut all = SignOut::last(it.outs.iter().chain(new).cloned());
    // Out of everything is a word for each account as well, for each of them can have to wait.
    if let Some(every) = all.iter().find(|one| one.on == here && one.of == OutOf::All).cloned() {
        if !every.stays {
            let each = host
                .can_leave(w)?
                .into_iter()
                .filter(|of| match of {
                    OutOf::Plan(agent, plan) if every.done => {
                        leaves::plans(w, agent).ok().and_then(|map| map.get(plan).copied()).is_some_and(|at| at > 0)
                    }
                    _ => true,
                })
                .map(|of| SignOut { of, done: false, ..every.clone() });
            all = SignOut::last(all.into_iter().chain(each));
        } else if every.stays {
            let of_it = |one: &&mut SignOut| one.on == here && one.at == every.at && one.waits();
            all.iter_mut().filter(of_it).for_each(|one| one.stays = true);
        }
    }
    all.retain(|one| !one.is_over(w.now));
    if all.len() > MOST {
        all.sort_by_key(|one| one.at);
        all.drain(..all.len() - MOST);
    }
    if all == it.outs {
        return Ok(None);
    }
    it.outs = all;
    for one in it.outs.iter_mut().filter(|one| one.on == here && one.waits()) {
        match one.of {
            OutOf::Service(id) => {
                servers::signs_out(w, id, one.at)?;
                one.done = true;
            }
            // The websites wait for a window, and agents for who works with them: see `leaves`.
            OutOf::All => {
                for service in w.servers()? {
                    servers::signs_out(w, service.id, one.at)?;
                }
            }
            _ => {}
        }
    }
    w.keep(SIGNED, Uuid::nil(), Some(&it))?;
    Ok(Some(it))
}

impl Core {
    /// Every window of the person, and never a guest.
    pub(crate) fn say_signed(&mut self, it: Signed) {
        self.send(&Down::Signed(it), |w| w.watches && w.guest.is_none());
    }
}

impl Host {
    /// A window of this computer says all that it knows. Every window hears of it when that is news.
    pub(crate) fn says_signed(self: &Arc<Self>, all: Vec<SignedSite>) -> Result<(), No> {
        let mut core = self.core();
        let says = |w: &mut Write| {
            let mut it = kept(w)?;
            let sites = joined(&it.sites, all, w.now);
            if sites == it.sites {
                return Ok(None);
            }
            it.sites = sites;
            w.keep(SIGNED, Uuid::nil(), Some(&it))?;
            Ok(Some(it))
        };
        if let Some(it) = core.store.write(Keep::Soon, says).map_err(failed)?.0 {
            core.say_signed(it);
        }
        Ok(())
    }
}
