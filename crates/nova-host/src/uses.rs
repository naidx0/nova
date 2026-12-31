//! When a session was used last, as the windows tell it. It is written down, so that a start does not make it anew, and
//! counted by the clock of this computer only.

use crate::{Host, unused};
use nova_model::{Ms, Thing, ThingId, Uses};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};

/// Whoever used something within this time is there.
const NOW: Ms = 90_000;
/// Under these names the store keeps when the person had a thing in hand, since when that is counted, and where words lie
/// that only one window has.
const USED: &str = "uses";
const COUNTS: &str = "uses-since";
const ONLY_THERE: &str = "only-there";

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Use {
    at: Ms,
    /// The clock was put back, and up to this time still to come all of it counted as the moment when that was seen.
    #[serde(default)]
    ahead: Ms,
}

fn used(w: &Write, thing: ThingId) -> Result<Use> {
    Ok(w.kept(USED, thing.0)?.unwrap_or_default())
}

/// What a window says of itself. `first`: it came just now, and tells what was used while it was away.
pub fn note(w: &mut Write, nova: ThingId, it: &Uses, first: bool) -> Result<()> {
    for (thing, ago) in &it.things {
        if w.thing(*thing)?.is_none() {
            continue;
        }
        let (at, was) = (w.now - (*ago).max(0), used(w, *thing)?);
        if at > was.at || was.at > w.now {
            w.keep(USED, thing.0, Some(&Use { at, ..was }))?;
            // Who opens one that is away only looks at it.
            if first {
                unused::comes_back(w, nova, *thing, Some(at))?;
            }
        }
    }
    it.only_here.iter().try_for_each(|thing| unused::comes_back(w, nova, *thing, None))?;
    w.keep(ONLY_THERE, it.window, Some(&it.only_here).filter(|it| !it.is_empty()))
}

/// Somebody has it in hand now.
pub fn used_now(w: &mut Write, thing: ThingId) -> Result<()> {
    let was = used(w, thing)?;
    w.keep(USED, thing.0, Some(&Use { at: w.now, ..was }))
}

/// Where words of the person lie that this computer does not have, also in a window that is shut.
pub fn only_there(w: &Write) -> Result<HashSet<ThingId>> {
    Ok(w.all_kept::<Vec<ThingId>>(ONLY_THERE)?.into_iter().flat_map(|it| it.1).collect())
}

/// Whether the person had it before them since the last thing that happened in it.
pub fn looked_at(w: &Write, it: &Thing) -> Result<bool> {
    Ok(w.kept::<Use>(USED, it.id.0)?.is_some_and(|is| (it.touched..=w.now).contains(&is.at)))
}

/// Nobody can tell what was used until now: this version is new here, or a window is there that does not say it.
pub fn count_anew(w: &mut Write, nova: ThingId) -> Result<()> {
    let now = w.now;
    w.keep(COUNTS, nova.0, Some(&now))
}

/// Since when all is counted. The first time it begins now.
pub fn counted(w: &mut Write, nova: ThingId) -> Result<Ms> {
    if let Some(since) = w.kept::<Ms>(COUNTS, nova.0)?.filter(|it| *it <= w.now) {
        return Ok(since);
    }
    count_anew(w, nova)?;
    Ok(w.now)
}

/// When one of these was used last. What lies in a time still to come counts as now, and that only once.
pub fn last(w: &mut Write, nova: ThingId, all: &[Thing]) -> Result<Ms> {
    let mut last = counted(w, nova)?;
    for it in all {
        let mut is = used(w, it.id)?;
        let far = it.touched.max(is.at);
        if far > w.now && far != is.ahead {
            is = Use { at: w.now, ahead: far };
            w.keep(USED, it.id.0, Some(&is))?;
        }
        last = [it.touched, is.at].into_iter().filter(|at| *at <= w.now).fold(last, Ms::max);
    }
    Ok(last)
}

impl Host {
    pub fn used_in(self: &Arc<Self>, window: u64, it: &Uses) {
        let mut core = self.core();
        let Some(from) = core.windows.get_mut(&window) else { return };
        let first = !std::mem::replace(&mut from.tells_uses, true);
        if it.things.iter().any(|it| it.1 < NOW) {
            crate::lock(&self.unused.there).somebody(nova_store::now());
        }
        // A full disk, say. Then the next minute tells it again, or this counts for less than it could.
        if let Ok(((), news)) = core.store.write(Keep::Soon, |w| note(w, self.nova, it, first)) {
            self.after(&mut core, news);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Kind, WorkspaceId};
    use nova_store::Store;
    use uuid::Uuid;

    const HOUR: Ms = 3_600_000;

    struct World {
        store: Store,
        nova: ThingId,
        thing: ThingId,
        window: Uuid,
        _folder: tempfile::TempDir,
    }

    impl World {
        /// One session in which something happened that long ago. Its uses count for much longer.
        fn new(touched: Ms) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let store = Store::open(&folder.path().join("nova.db")).unwrap();
            let (nova, thing, window) = (ThingId::new(), ThingId::new(), Uuid::now_v7());
            let mut it = Self { store, nova, thing, window, _folder: folder };
            it.write(|w| w.keep(COUNTS, nova.0, Some(&(w.now - 1_000 * HOUR))));
            let kind = Kind::Thread { pick: None };
            it.write(|w| {
                let at = w.now - touched;
                w.put_thing(Thing::new(thing, WorkspaceId::new(), kind, "One".into(), at))?;
                w.change_thing(thing, |it| it.touched = at)
            });
            it
        }

        fn write<T>(&mut self, does: impl FnOnce(&mut Write) -> Result<T>) -> T {
            self.store.write(Keep::Soon, does).unwrap().0
        }

        /// Hours since it was used.
        fn hours(&mut self) -> Ms {
            self.hours_at(0)
        }

        fn hours_at(&mut self, ahead: Ms) -> Ms {
            let (nova, thing) = (self.nova, self.thing);
            self.write(|w| {
                w.now += ahead;
                let one = w.thing(thing)?.unwrap();
                Ok((w.now - last(w, nova, &[one])? + HOUR / 2).div_euclid(HOUR))
            })
        }

        fn tells(&mut self, ago: Ms) {
            let nova = self.nova;
            let it = Uses { window: self.window, things: vec![(self.thing, ago)], only_here: vec![] };
            self.write(|w| note(w, nova, &it, false));
        }
    }

    #[test]
    fn what_happened_in_it_and_what_the_person_did_count_alike() {
        let mut w = World::new(20 * HOUR);
        assert_eq!(w.hours(), 20, "news");
        w.tells(5 * HOUR);
        assert_eq!(w.hours(), 5, "read, typed, scrolled");
        // The phone was used before that and says it later.
        w.tells(9 * HOUR);
        assert_eq!(w.hours(), 5);
        let id = w.thing;
        w.write(|w| {
            let now = w.now;
            w.change_thing(id, |it| it.touched = now)
        });
        assert_eq!(w.hours(), 0);
    }

    #[test]
    fn it_is_as_old_as_it_was_after_a_start() {
        let mut w = World::new(20 * HOUR);
        w.tells(5 * HOUR);
        w.store = Store::open(&w._folder.path().join("nova.db")).unwrap();
        assert_eq!(w.hours(), 5);
    }

    #[test]
    fn it_is_counted_anew_when_nobody_could_tell_until_now() {
        let mut w = World::new(20 * HOUR);
        let nova = w.nova;
        w.write(|w| w.keep::<Ms>(COUNTS, nova.0, None));
        assert_eq!(w.hours(), 0, "the first time with this version");
        assert_eq!(w.hours_at(3 * HOUR), 3);
        w.write(|w| {
            w.now += 3 * HOUR;
            count_anew(w, nova)
        });
        assert_eq!(w.hours_at(4 * HOUR), 1, "an older window was there until then");
    }

    #[test]
    fn a_time_to_come_counts_as_now_and_only_once() {
        // The clock was a hundred hours ahead when something happened there, and then it was put right.
        let mut w = World::new(-100 * HOUR);
        assert_eq!(w.hours(), 0);
        assert_eq!(w.hours_at(2 * HOUR), 2);
        assert_eq!(w.hours_at(12 * HOUR), 12);
        w.tells(0);
        assert_eq!(w.hours(), 0);
        // A window that says that it was used in a while.
        let mut w = World::new(20 * HOUR);
        w.tells(-7 * HOUR);
        assert_eq!(w.hours(), 0);
        assert_eq!(w.hours_at(HOUR), 1);
        // When counting began lies ahead too.
        let nova = w.nova;
        w.write(|w| w.keep(COUNTS, nova.0, Some(&(w.now + 50 * HOUR))));
        assert_eq!(w.hours(), 0);
        assert_eq!(w.hours_at(2 * HOUR), 2);
    }

    #[test]
    fn words_that_only_one_window_has_are_known_until_it_says_otherwise() {
        let mut w = World::new(0);
        let (nova, thing, other) = (w.nova, w.thing, ThingId::new());
        let says = |window, only_here| Uses { window, things: vec![], only_here };
        let (first, second) = (w.window, Uuid::now_v7());
        w.write(|w| note(w, nova, &says(first, vec![thing]), true));
        w.write(|w| note(w, nova, &says(second, vec![other]), true));
        assert_eq!(w.write(|w| only_there(w)), [thing, other].into());
        w.write(|w| note(w, nova, &says(first, vec![]), false));
        assert_eq!(w.write(|w| only_there(w)), [other].into());
    }

    #[test]
    fn it_was_looked_at_when_the_person_was_there_after_the_last_news() {
        let mut w = World::new(5 * HOUR);
        let seen = |w: &mut World| {
            let id = w.thing;
            w.write(|w| looked_at(w, &w.thing(id)?.unwrap()))
        };
        assert!(!seen(&mut w));
        w.tells(6 * HOUR);
        assert!(!seen(&mut w));
        w.tells(4 * HOUR);
        assert!(seen(&mut w));
    }

    #[test]
    fn what_is_gone_leaves_nothing() {
        let mut w = World::new(5 * HOUR);
        let id = w.thing;
        w.tells(0);
        w.write(|w| w.delete_thing(id));
        w.tells(0);
        assert_eq!(w.write(|w| w.all_kept::<Use>(USED)).len(), 0);
    }
}
