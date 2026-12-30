//! When a session was used last, as the windows tell it. Nobody writes it down yet.

use nova_model::{Ms, Thing, ThingId, Uses};
use nova_store::{Result, Write};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const USED: &str = "uses";
const COUNTS: &str = "uses-since";

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Use {
    at: Ms,
}

pub fn note(_: &mut Write, _: &Uses) -> Result<()> {
    Ok(())
}

pub fn only_there(_: &Write) -> Result<HashSet<ThingId>> {
    Ok(HashSet::new())
}

pub fn looked_at(_: &Write, _: &Thing) -> Result<bool> {
    Ok(false)
}

pub fn count_anew(_: &mut Write, _: ThingId) -> Result<()> {
    Ok(())
}

pub fn last(_: &mut Write, _: ThingId, all: &[Thing]) -> Result<Ms> {
    Ok(all.iter().map(|it| it.touched).max().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::{Kind, WorkspaceId};
    use nova_store::{Keep, Store};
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
            let it = Uses { window: self.window, things: vec![(self.thing, ago)], only_here: vec![] };
            self.write(|w| note(w, &it));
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
        let (thing, other) = (w.thing, ThingId::new());
        let says = |window, only_here| Uses { window, things: vec![], only_here };
        let (first, second) = (w.window, Uuid::now_v7());
        w.write(|w| note(w, &says(first, vec![thing])));
        w.write(|w| note(w, &says(second, vec![other])));
        assert_eq!(w.write(|w| only_there(w)), [thing, other].into());
        w.write(|w| note(w, &says(first, vec![])));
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
