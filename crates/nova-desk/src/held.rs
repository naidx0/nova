//! Every row a window knows of. The one place where a row goes in and out, so what is counted and sorted beside them follows
//! by itself, and nobody who asks has to go through all of them. Nearly all are sessions that are settled: what is looked at in
//! every picture never touches those.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::mem::{Discriminant, discriminant};

use nova_model::{Decided, Fares, InRow, Kind, Mark, Ms, Row, Thing, ThingId};
use uuid::Uuid;

use crate::weighs;

#[derive(Clone)]
pub(crate) struct Held {
    pub h: usize,
    pub row: Row,
    /// Another one each time that it goes in.
    pub turn: u64,
}

/// As its computer says it. Of a letter that is done only its line is looked at, and there are more of them each day: what
/// was written in it stays with its computer, which says it again when one takes that back.
pub(crate) fn lean(mut row: Row) -> Row {
    if let Row::Decision(it) = &mut row
        && it.state != Decided::Open
    {
        (it.whole, it.draft) = Default::default();
    }
    row
}

impl Held {
    pub fn new(h: usize, row: Row) -> Self {
        Self { h, row, turn: 0 }
    }
}

#[derive(Default)]
pub(crate) struct Rows {
    /// Each lies beside its place: a row has 1.6 KB, and a table up to twice as many places as rows.
    all: HashMap<Uuid, Box<Held>>,
    by: By,
    /// What went in or out that the list of the settled ones is made of, and what says who helps whom.
    turns: Turns,
    /// How many rows were gone through so far.
    seen: Cell<u64>,
}

/// Numbers that are another one after a change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turns {
    pub settled: u64,
    pub kin: u64,
    /// A card came, went or changed.
    pub decided: u64,
    /// A session began to work, ended that, or is on another computer.
    pub works: u64,
    /// Any row went in or out: the last of them has this number.
    pub all: u64,
    /// A project came, went or changed.
    pub projects: u64,
    /// All of one computer went to another one.
    pub moved: u64,
}

/// All of it can be made anew from the rows, and is the same then.
#[derive(Debug, Default, PartialEq)]
struct By {
    /// Sessions that are not settled, or work or ask all the same.
    awake: BTreeSet<ThingId>,
    /// The settled ones that ask nothing, the last one first.
    settled: BTreeSet<PutAway>,
    /// Whoever names this one as whom it helps, or as what it goes with.
    kin: HashMap<ThingId, BTreeSet<ThingId>>,
    /// Those that help and failed or ask.
    troubled: BTreeSet<ThingId>,
    /// Those of the awake ones that are done and nobody looked at yet.
    fresh: BTreeSet<ThingId>,
    /// Those that their computer put away by itself, until the person has heard of it.
    tidied: BTreeSet<ThingId>,
    pages: BTreeSet<ThingId>,
    /// How many are in a group of the person.
    groups: BTreeMap<String, usize>,
    /// Everything that is no session, by its kind.
    others: HashMap<Discriminant<Row>, BTreeSet<Uuid>>,
    /// How many rows of a computer nobody here can read.
    odd: HashMap<usize, usize>,
}

/// What the place of others follows from: whose carrier is there, and whom a routine began.
type Kin = (Option<ThingId>, Option<ThingId>, bool, bool, bool, Ms);

fn kin(it: &Thing) -> Kin {
    (it.from, it.with, it.inside, it.is_thread(), it.routine.is_some(), it.made)
}

pub(crate) fn is_awake(it: &Thing) -> bool {
    !it.settled || it.busy()
}

fn less<K: std::hash::Hash + Eq, V: Ord>(all: &mut HashMap<K, BTreeSet<V>>, of: K, it: &V) {
    if let Some(its) = all.get_mut(&of) {
        its.remove(it);
        if its.is_empty() {
            all.remove(&of);
        }
    }
}

/// The place of a settled one: what was put away last is first. When it last worked counts for nothing, because that changes.
pub type PutAway = (Reverse<Ms>, ThingId);

pub fn put_away(it: &Thing) -> PutAway {
    (Reverse(it.put_away()), it.id)
}

impl By {
    fn goes_in(&mut self, id: Uuid, held: &Held) {
        let Row::Thing(it) = &held.row else {
            self.others.entry(discriminant(&held.row)).or_default().insert(id);
            if matches!(held.row, Row::Unknown(_)) {
                *self.odd.entry(held.h).or_default() += 1;
            }
            return;
        };
        let id = ThingId(id);
        if is_awake(it) {
            self.awake.insert(id);
        }
        if it.settled && it.mark != Mark::Asks {
            self.settled.insert(put_away(it));
        }
        for of in [it.from, it.with].into_iter().flatten() {
            self.kin.entry(of).or_default().insert(id);
        }
        if troubles(it) {
            self.troubled.insert(id);
        }
        if is_fresh(it) {
            self.fresh.insert(id);
        }
        if it.tidied && it.settled {
            self.tidied.insert(id);
        }
        if matches!(it.kind, Kind::Page { .. }) {
            self.pages.insert(id);
        }
        if let Some(group) = grouped(it) {
            *self.groups.entry(group.clone()).or_default() += 1;
        }
    }

    fn goes_out(&mut self, id: Uuid, held: &Held) {
        let Row::Thing(it) = &held.row else {
            less(&mut self.others, discriminant(&held.row), &id);
            if matches!(held.row, Row::Unknown(_))
                && let Some(odd) = self.odd.get_mut(&held.h)
            {
                *odd -= 1;
                if *odd == 0 {
                    self.odd.remove(&held.h);
                }
            }
            return;
        };
        let id = ThingId(id);
        self.awake.remove(&id);
        self.settled.remove(&put_away(it));
        for of in [it.from, it.with].into_iter().flatten() {
            less(&mut self.kin, of, &id);
        }
        self.troubled.remove(&id);
        self.fresh.remove(&id);
        self.tidied.remove(&id);
        self.pages.remove(&id);
        if let Some(group) = grouped(it)
            && let Some(many) = self.groups.get_mut(group)
        {
            *many -= 1;
            if *many == 0 {
                self.groups.remove(group);
            }
        }
    }
}

/// The group in the list at the left. A page of the web carries that of its tab.
fn grouped(it: &Thing) -> Option<&String> {
    it.group.as_ref().filter(|_| !it.kind.is_site())
}

/// It helps, and it asks or failed and nobody has said yet what now.
fn troubles(it: &Thing) -> bool {
    it.from.is_some()
        && it.is_thread()
        && (it.mark == Mark::Asks || it.undecided() && it.fares(Ms::MIN) == (Fares::Stopped { failed: true }))
}

/// It is done, nobody looked at it yet, and it helps no other one.
fn is_fresh(it: &Thing) -> bool {
    is_awake(it) && it.mark == Mark::Fresh && it.is_thread() && it.from.is_none()
}

impl Rows {
    pub fn insert(&mut self, id: Uuid, mut held: Held) -> Option<Held> {
        let its = self.all.remove(&id);
        self.turned(its.as_deref(), Some(&held));
        held.turn = self.turns.all;
        if let Some(old) = &its {
            self.by.goes_out(id, old);
        }
        self.by.goes_in(id, &held);
        // One that only changes keeps its piece: that comes with each step of a session.
        let (its, old) = match its {
            Some(mut its) => {
                let old = std::mem::replace(&mut *its, held);
                (its, Some(old))
            }
            None => (Box::new(held), None),
        };
        self.all.insert(id, its);
        old
    }

    pub fn remove(&mut self, id: &Uuid) -> Option<Held> {
        let old = self.all.remove(id)?;
        self.turned(Some(&old), None);
        self.by.goes_out(*id, &old);
        Some(*old)
    }

    /// All that is on one computer is on the other from now on.
    pub fn moves(&mut self, from: usize, to: usize) {
        self.all.values_mut().filter(|it| it.h == from).for_each(|it| it.h = to);
        self.turns.works += 1;
        self.turns.moved += 1;
        if let Some(odd) = self.by.odd.remove(&from) {
            *self.by.odd.entry(to).or_default() += odd;
        }
    }

    fn turned(&mut self, old: Option<&Held>, new: Option<&Held>) {
        let card = |it: Option<&Held>| it.is_some_and(|it| matches!(it.row, Row::Decision(_)));
        self.turns.decided += u64::from(card(old) || card(new));
        let project = |it: Option<&Held>| it.is_some_and(|it| matches!(it.row, Row::Workspace(_)));
        self.turns.projects += u64::from(project(old) || project(new));
        self.turns.all += 1;
        let works = |it: Option<&Held>| {
            it.is_some_and(|it| matches!(&it.row, Row::Thing(it) if matches!(it.mark, Mark::Working { .. })))
        };
        self.turns.works += u64::from(works(old) != works(new));
        let (old, new) = (old.and_then(|it| Thing::seen(&it.row)), new.and_then(|it| Thing::seen(&it.row)));
        let rests = |it: &Thing| (it.settled && it.mark != Mark::Asks).then_some((put_away(it), it.mark == Mark::Idle));
        let kin = old.map(kin) != new.map(kin);
        self.turns.kin += u64::from(kin);
        self.turns.settled += u64::from(kin || old.and_then(rests) != new.and_then(rests));
    }

    pub fn reserve(&mut self, more: usize) {
        self.all.reserve(more);
    }

    /// How many places the table has, and what they take beside the rows that are in it.
    pub fn places(&self) -> (usize, usize) {
        let many = self.all.capacity();
        (many, weighs::room::<(Uuid, Box<Held>)>(many))
    }

    pub fn get(&self, id: &Uuid) -> Option<&Held> {
        self.all.get(id).map(Box::as_ref)
    }

    pub fn contains_key(&self, id: &Uuid) -> bool {
        self.all.contains_key(id)
    }

    /// Every single one. Not for anything that is asked in a picture.
    pub fn iter(&self) -> impl Iterator<Item = (&Uuid, &Held)> {
        self.all.iter().inspect(|_| self.sees()).map(|(id, it)| (id, &**it))
    }

    pub fn keys(&self) -> impl Iterator<Item = &Uuid> {
        self.iter().map(|it| it.0)
    }

    pub fn values(&self) -> impl Iterator<Item = &Held> {
        self.iter().map(|it| it.1)
    }

    fn sees(&self) {
        self.seen.set(self.seen.get() + 1);
    }

    fn of<'a>(&'a self, ids: impl Iterator<Item = &'a ThingId>) -> impl Iterator<Item = &'a Thing> {
        ids.filter_map(|id| Thing::seen(&self.looked(&id.0)?.row))
    }

    /// Whatever is not settled, or works or asks all the same.
    pub fn awake(&self) -> impl Iterator<Item = &Thing> {
        self.of(self.by.awake.iter())
    }

    /// What is settled and asks nothing, what was put away last first.
    pub fn settled(&self) -> impl Iterator<Item = &Thing> {
        self.of(self.by.settled.iter().map(|it| &it.1))
    }

    /// Whoever helps this one or goes with it.
    pub fn kin(&self, of: ThingId) -> impl Iterator<Item = &Thing> {
        self.of(self.by.kin.get(&of).into_iter().flatten())
    }

    pub fn troubled(&self) -> impl Iterator<Item = &Thing> {
        self.of(self.by.troubled.iter())
    }

    pub fn fresh(&self) -> impl Iterator<Item = &Thing> {
        self.of(self.by.fresh.iter())
    }

    pub fn tidied(&self) -> impl Iterator<Item = &Thing> {
        self.of(self.by.tidied.iter())
    }

    pub fn pages(&self) -> impl Iterator<Item = &Thing> {
        self.of(self.by.pages.iter())
    }

    pub fn groups(&self) -> impl Iterator<Item = &str> {
        self.by.groups.keys().map(String::as_str)
    }

    /// Everything that is no session.
    pub fn others(&self) -> impl Iterator<Item = &Held> {
        self.by.others.values().flatten().filter_map(|id| self.looked(id))
    }

    /// All of one kind. Of sessions that is every single one.
    pub fn every<'a, T: InRow + 'a>(&'a self) -> impl Iterator<Item = (&'a T, usize)> {
        let is = |ids: &&BTreeSet<Uuid>| {
            ids.first().and_then(|id| self.all.get(id)).is_some_and(|it| T::seen(&it.row).is_some())
        };
        let sessions = (T::NAME == Thing::NAME).then(|| self.values());
        let others = self.by.others.values().find(is).into_iter().flatten().filter_map(|id| self.looked(id));
        sessions.into_iter().flatten().chain(others).filter_map(|it| Some((T::seen(&it.row)?, it.h)))
    }

    fn looked(&self, id: &Uuid) -> Option<&Held> {
        self.sees();
        self.get(id)
    }

    pub fn is_odd(&self, h: usize) -> bool {
        self.by.odd.contains_key(&h)
    }

    pub fn turns(&self) -> Turns {
        self.turns
    }

    pub fn seen(&self) -> u64 {
        self.seen.get()
    }

    /// Whether all that is kept beside the rows is what one gets who goes through every one of them.
    pub fn fits(&self) -> bool {
        let mut by = By::default();
        self.all.iter().for_each(|(id, it)| by.goes_in(*id, it));
        by == self.by
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{Desk, Last};
    use nova_model::{Decision, DecisionId, HostId, Work, Workspace, WorkspaceId};

    fn id(n: u64) -> Uuid {
        Uuid::from_u128(u128::from(n) + 1)
    }

    /// Rows come, change, go and move to another computer, all by chance. After each what stands beside them is what one gets
    /// who goes through all of them.
    #[test]
    fn what_stands_beside_the_rows_is_what_they_say() {
        let (mut rows, mut seed) = (Rows::default(), 7_u64);
        let mut to = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        let mut most = 0;
        for step in 0..3_000 {
            let (own, h) = (id(to(60)), to(3) as usize);
            let row = match to(12) {
                0 | 1 => None,
                2 => Some(Row::Unknown(serde_json::json!({ "later": { "id": own } }))),
                3 => Some(Row::Workspace(Workspace::new(WorkspaceId(own), "a".into(), None, 1))),
                at => {
                    let page = Kind::Page { url: String::new(), profile: nova_model::Profile::Agents };
                    let kind = if at == 4 { page } else { Kind::Thread { pick: None } };
                    let mut it = Thing::new(ThingId(own), WorkspaceId(id(99)), kind, "b".into(), to(9) as Ms);
                    it.mark = [Mark::Seen, Mark::Asks, Mark::Stopped, Mark::Idle, Mark::Working { work: Work::Run }]
                        [to(5) as usize];
                    (it.settled, it.touched) = (to(2) == 0, to(50) as Ms);
                    it.settled_at = (to(2) == 0).then(|| to(50) as Ms);
                    it.from = (to(2) == 0).then(|| ThingId(id(to(60))));
                    it.with = (to(4) == 0).then(|| ThingId(id(to(60))));
                    it.group = (to(3) == 0).then(|| format!("Group {}", to(4)));
                    Some(Row::Thing(it))
                }
            };
            match row {
                Some(row) => drop(rows.insert(own, Held::new(h, row))),
                None => drop(rows.remove(&own)),
            }
            if to(40) == 0 {
                rows.moves(to(3) as usize, h);
            }
            assert!(rows.fits(), "after {step} changes");
            most = most.max(rows.all.len());
        }
        assert!(most > 40, "{most} rows are too few to say anything");
    }

    /// A table has up to twice as many places as rows, and each took the 1.6 KB of a row, also an empty one: half of the 7 MB for
    /// 2,000 sessions were there for nobody.
    #[test]
    fn a_place_without_a_row_takes_next_to_nothing() {
        let mut rows = Rows::default();
        rows.reserve(2_000);
        for n in 0..2_000 {
            let it = Thing::new(ThingId(id(n)), WorkspaceId(id(9_999)), Kind::Thread { pick: None }, "a".into(), 1);
            rows.insert(id(n), Held::new(0, Row::Thing(it)));
        }
        let ((places, room), its) = (rows.places(), weighs::room::<Held>(2_000));
        assert!(places >= 2_000 && room < its / 20, "{places} places take {room} bytes beside the {its} of the rows");
    }

    /// Each step of a session changes its row, and the time of it every second. Nobody asks for new memory for that.
    #[test]
    fn a_row_that_changes_stays_where_it_lies() {
        let mut rows = Rows::default();
        let mut puts = |n: u64, name: &str| {
            let it = Thing::new(ThingId(id(n)), WorkspaceId(id(99)), Kind::Thread { pick: None }, name.into(), 1);
            let old = rows.insert(id(n), Held::new(0, Row::Thing(it)));
            let (new, old) = (rows.get(&id(n)).unwrap(), old.and_then(|it| Some(Thing::seen(&it.row)?.name.clone())));
            (std::ptr::from_ref(new).addr(), Thing::seen(&new.row).unwrap().name.clone(), old)
        };
        let (first, other) = (puts(1, "a"), puts(2, "b"));
        assert_ne!(first.0, other.0);
        for (was, now) in [("a", "c"), ("c", "d"), ("d", "e")] {
            assert_eq!(puts(1, now), (first.0, now.into(), Some(was.into())));
        }
    }

    /// A step of one that helps goes through nothing that is settled.
    #[test]
    fn whoever_is_settled_is_not_gone_through_for_what_goes_on() {
        let mut rows = Rows::default();
        for n in 0..1_000 {
            let mut it = Thing::new(ThingId(id(n)), WorkspaceId(id(9_999)), Kind::Thread { pick: None }, "a".into(), 1);
            (it.settled, it.from) = (n >= 10, (n < 5).then(|| ThingId(id(500))));
            rows.insert(id(n), Held::new(0, Row::Thing(it)));
        }
        assert_eq!((rows.awake().count(), rows.kin(ThingId(id(500))).count(), rows.seen()), (10, 5, 15));
        assert_eq!((rows.settled().count(), rows.is_odd(0)), (990, false));
    }

    /// A letter has twenty times the words of a session, and what is empty here is never given back.
    #[test]
    fn room_is_made_for_what_was_kept_by_its_number_and_not_by_its_words() {
        let mut kept = serde_json::to_string(&Last { id: Some(HostId(id(1))), ..Last::default() }).unwrap();
        for n in 2..102 {
            let mut it = Decision::new(DecisionId(id(n)), "mail", "Hello", "", 1);
            it.whole = "word ".repeat(1_600);
            kept += "\n";
            kept += &serde_json::to_string(&Row::Decision(it)).unwrap();
        }
        let rows = Desk::open([("host-1".into(), kept.into_bytes())], 2, [7; 16]).rows;
        assert_eq!(rows.all.len(), 100);
        assert!(rows.all.capacity() < 500, "room for {} rows", rows.all.capacity());
    }

    /// A version before this one kept all of its words.
    #[test]
    fn the_words_of_a_letter_that_is_done_are_not_read_from_what_was_kept() {
        let mut kept = serde_json::to_string(&Last { id: Some(HostId(id(1))), ..Last::default() }).unwrap();
        for (n, state) in (2..).zip([Decided::Open, Decided::Passed { at: 1 }, Decided::Chosen { choice: 0, at: 1 }]) {
            let mut it = Decision::new(DecisionId(id(n)), "mail", "Hello", "", 1);
            (it.whole, it.draft, it.state) = ("word ".repeat(1_600), "Yes".into(), state);
            kept += "\n";
            kept += &serde_json::to_string(&Row::Decision(it)).unwrap();
        }
        let desk = Desk::open([("host-1".into(), kept.into_bytes())], 2, [7; 16]);
        let with = |it: &&Decision| !it.whole.is_empty() && !it.draft.is_empty();
        assert_eq!(desk.decisions().count(), 3);
        assert_eq!(desk.decisions().filter(with).map(|it| &it.state).collect::<Vec<_>>(), [&Decided::Open]);
    }
}
