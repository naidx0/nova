//! Where the person is signed in on this computer. Its windows know that, for the browser is in them: each says what it saw. Here
//! that is put together and kept, so that the other computers of the person hear it also when no window is open.

use crate::{Host, failed, memory::secret};
use nova_model::{Down, Ms, No, Signed, SignedSite, origin_of, signed::MOST};
use nova_store::{Keep, Write};
use std::{cmp::Reverse, collections::BTreeMap, sync::Arc};
use uuid::Uuid;

const SIGNED: &str = "signed";
/// No way to a form is so long.
const LONG: usize = 500;
/// So long a window that knows nothing of it may be shut until the name of a site goes at which one is signed out.
const FORGETS: Ms = 90 * 24 * 60 * 60 * 1_000;

pub fn kept(w: &Write) -> nova_store::Result<Signed> {
    Ok(w.kept(SIGNED, Uuid::nil())?.unwrap_or_default())
}

/// As another computer may hear it. A key can be a part of the way to a form, too.
fn clean(it: SignedSite) -> Option<SignedSite> {
    let it = it.plain()?;
    let shows = it.address.len() > LONG || it.address.split('/').any(secret);
    let address = if shows { origin_of(&it.address)? } else { it.address };
    (address.len() <= LONG).then_some(SignedSite { address, ..it })
}

/// What a window says, put to what is known. Of two that say something else of one site the one counts that is so since later.
fn joined(had: &[SignedSite], new: Vec<SignedSite>, now: Ms) -> Vec<SignedSite> {
    let mut all: BTreeMap<_, _> = had.iter().map(|it| (it.site.clone(), it.clone())).collect();
    for it in new.into_iter().filter_map(clean) {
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
            core.send(&Down::Signed(it), |w| w.watches && w.guest.is_none());
        }
        Ok(())
    }
}
