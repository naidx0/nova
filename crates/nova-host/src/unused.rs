//! Puts away what nobody used for as long as the person chose. `tidy` says what stays, `uses` when something was used.
//!
//! Nothing goes in the first moments of a morning: after a start and after a sleep somebody first has to be there for a
//! while. Then it goes a few at a time.

use crate::{
    Host,
    acts::perform,
    loops,
    stays::{Around, Links, Piece, Programs, stays},
    tools, uses,
};
use nova_agents::runs;
use nova_model::{Act, Ms, Thing, ThingId, Tidy, Who};
use nova_store::{Finder, Keep, Result, Write, now};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::{sync::Notify, time::timeout};

const MINUTE: Ms = 60_000;
const HOUR: Ms = 60 * MINUTE;
/// So long somebody was there before anything goes.
const THERE: Ms = 10 * MINUTE;
/// Who was there twice within this time was there between as well. A window tells it once a minute at most.
const STILL: Ms = 5 * MINUTE / 2;
/// The look came later than it was to come by more than this: the computer slept, or its clock was put on.
const SLEPT: Ms = 90_000;
/// So long after it came a window has told what was used there, or it is too old to know that.
const TELLS: Ms = 2 * MINUTE;
/// So many go in one look, and so many are asked about in it.
const FEW: usize = 3;
const ASKED: usize = 50;
/// It looks each time that `Limits::tick` says while there is something to do, and else each of so many times: five
/// minutes. What is old enough and stays for another reason is asked about again then, and that the computer slept is seen.
const SELDOM: u32 = 10;
/// What ran for a session then runs still, for so many times. Only that asks the system about all of its programs.
const RAN: u32 = 60;

/// Whether somebody was there for long enough since the engine began or the computer slept.
#[derive(Debug, Default)]
pub struct There {
    seen: Option<Ms>,
    long: Ms,
    /// When the next look was to come.
    next: Option<Ms>,
    looked: Ms,
}

impl There {
    /// Somebody uses a window now.
    pub fn somebody(&mut self, now: Ms) {
        let since = self.seen.replace(now).map(|at| now - at);
        self.long += since.filter(|it| (0..=STILL).contains(it)).unwrap_or(0);
    }

    fn looks(&mut self, now: Ms) {
        if self.next.is_some_and(|next| now > next + SLEPT) || now < self.looked {
            (self.seen, self.long) = (None, 0);
        }
        self.looked = now;
    }

    /// The computer slept in the middle of the look that goes on. No look takes so long.
    fn slept(&self, now: Ms) -> bool {
        now > self.looked + HOUR
    }

    /// The look is through, and the next one comes after this.
    fn waits(&mut self, now: Ms, wait: Ms) {
        // From its beginning when it slept, or nobody would ever see that.
        self.next = Some(if self.slept(now) { self.looked } else { now } + wait);
    }

    /// How long somebody still has to be there.
    fn left(&self) -> Ms {
        (THERE - self.long).max(0)
    }
}

/// What wakes the look, and what it goes by from one time to the next.
#[derive(Default)]
pub struct Unused {
    pub there: std::sync::Mutex<There>,
    /// The person chose another time.
    pub chosen: Notify,
}

/// What one look finds.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// Nothing that the store or a window knows keeps these.
    may: Vec<ThingId>,
    /// When the next one is old enough.
    next: Option<Ms>,
    /// Not all were asked about. The next look goes on after this one.
    more: Option<ThingId>,
}

/// After how long, if at all.
fn after(w: &Write, nova: ThingId) -> Result<Option<Ms>> {
    let hours = w.thing(nova)?.and_then(|it| it.tidy).unwrap_or(Tidy::FIRST).hours;
    Ok((hours > 0).then_some(Ms::from(hours) * HOUR))
}

/// Since when nobody used any part of it.
fn since(w: &mut Write, nova: ThingId, piece: &Piece) -> Result<Ms> {
    let all: Vec<Thing> = piece.all().cloned().collect();
    uses::last(w, nova, &all)
}

/// The sessions of the person that are not away, by their numbers. What helps goes with whom it helps, and is not asked
/// about by itself: of a hundred that are away the helpers would hold up all others.
fn open_ones(finder: &Finder, nova: ThingId) -> Result<Vec<Thing>> {
    let mut all = finder.things()?.0;
    all.retain(Thing::is_thread);
    let threads: HashSet<_> = all.iter().map(|it| it.id).filter(|it| *it != nova).collect();
    all.retain(|it| !it.settled && !it.inside && it.from.is_none_or(|from| !threads.contains(&from)));
    all.sort_unstable_by_key(|it| it.id);
    Ok(all)
}

/// `all`: the open sessions by their numbers, as they stood a moment ago.
fn look(w: &mut Write, around: &Around, all: &[Thing], long: Ms, behind: Option<ThingId>) -> Result<Found> {
    let (mut found, mut asked) = (Found::default(), 0);
    for it in all.iter().filter(|it| it.id != around.nova && behind.is_none_or(|id| it.id > id)) {
        let mut due = it.touched + long;
        if due <= w.now {
            // Its session is on another computer, and that one says when it goes.
            if tools::afar::is_owned(w, it.id)? {
                continue;
            }
            if asked == ASKED || found.may.len() == FEW {
                return Ok(found);
            }
            (asked, found.more) = (asked + 1, Some(it.id));
            due = since(w, around.nova, &Piece::of(w, it.id)?)? + long;
            if due <= w.now {
                if stays(w, around, it.id).is_none() {
                    found.may.push(it.id);
                }
                continue;
            }
        }
        found.next = Some(found.next.map_or(due, |next| next.min(due)));
    }
    found.more = None;
    Ok(found)
}

/// Asks all once more, as anything can have happened since the look, and puts away what nothing holds.
fn put_away(w: &mut Write, around: &Around, long: Ms, may: &[ThingId]) -> Result<Vec<ThingId>> {
    let mut gone = vec![];
    for id in may {
        if stays(w, around, *id).is_some() || since(w, around.nova, &Piece::of(w, *id)?)? + long > w.now {
            continue;
        }
        settles(w, around.nova, *id, true)?;
        w.change_thing(*id, |it| (it.tidied, it.by_itself) = (true, true))?;
        gone.push(*id);
    }
    Ok(gone)
}

fn settles(w: &mut Write, nova: ThingId, id: ThingId, settled: bool) -> Result<()> {
    perform(w, &Act::Settle { id, settled, at: None }, Who::Agent(nova), nova, true, |_| true).map(drop)
}

/// Something of it was used before it went, and nobody could tell that then, or words lie there that nobody has sent: it
/// is as if it had never gone.
pub fn comes_back(w: &mut Write, nova: ThingId, id: ThingId, used: Option<Ms>) -> Result<()> {
    let mut at = Some(id);
    // What was used may be a page or a helper of it. No chain is longer.
    for _ in 0..8 {
        let Some(it) = at.map(|id| w.thing(id)).transpose()?.flatten() else { return Ok(()) };
        if it.settled && it.tidied {
            let held = match (used, after(w, nova)?) {
                (Some(used), Some(long)) => used + long > it.put_away(),
                _ => true,
            };
            return if held { settles(w, nova, it.id, false) } else { Ok(()) };
        }
        at = it.with.or(it.from);
    }
    Ok(())
}

/// What one look leaves for the next.
#[derive(Default)]
struct Round {
    behind: Option<ThingId>,
    /// What ran, and until when that is good enough to say that something stays. It never says that something may go.
    ran: Programs,
    until: Ms,
    /// Where sessions led to then, and whether that is still good enough for the same. Else it only saves reading.
    links: Links,
    led: bool,
}

impl Host {
    /// One look, and how long until the next.
    async fn puts_unused_away(self: &Arc<Self>, round: &mut Round) -> Result<Option<Duration>> {
        let (tick, seldom) = (self.limits.tick, self.limits.tick * SELDOM);
        // All of them at once, and nobody waits for the engine meanwhile.
        let finder = self.finds()?;
        let nova = self.nova;
        let open = tokio::task::spawn_blocking(move || open_ones(&finder, nova));
        let open: Vec<Thing> = loops::joined(open.await).unwrap_or(Ok(vec![]))?;
        let (long, found, left) = {
            let mut core = self.core();
            let at = now();
            let unknown = core.windows.values().filter(|it| it.shows() && !it.tells_uses);
            let (untold, old) = unknown.fold((0, false), |(n, old), it| (n + 1, old || at - it.came > TELLS));
            let anew = std::mem::take(&mut core.untold) || old;
            let needed = core.needed(self);
            // What runs now is looked at only when nothing else holds one.
            if at >= round.until || round.until - at > Ms::from(RAN) * tick.as_millis() as Ms {
                round.ran = Programs::default();
                round.led = false;
            }
            let nowhere = Links::default();
            let links = if round.led { &round.links } else { &nowhere };
            let around = core.around(self, &needed, Some(&round.ran), Some(links));
            loops::held(self, "looks", String::new);
            let ((long, found, left), news) = core.store.write(Keep::Soon, |w| {
                // By one clock with what is old enough: between two looks at it the computer may fall asleep.
                let left = {
                    let mut there = crate::lock(&self.unused.there);
                    there.looks(w.now);
                    there.left()
                };
                if anew {
                    uses::count_anew(w, self.nova)?;
                }
                uses::counted(w, self.nova)?;
                let Some(long) = after(w, self.nova)? else { return Ok((None, Found::default(), left)) };
                let found = if untold > 0 { Found::default() } else { look(w, &around, &open, long, round.behind)? };
                Ok((Some(long), found, left))
            })?;
            self.after(&mut core, news);
            let Some(long) = long else { return Ok(None) };
            if untold > 0 {
                return Ok(Some(if old { seldom } else { tick }));
            }
            (long, found, left)
        };
        if left > 0 && !found.may.is_empty() {
            return Ok(Some(Duration::from_millis(left as u64).clamp(tick, seldom)));
        }
        round.behind = found.more;
        if !found.may.is_empty() {
            let shells = self.terminals.shells();
            // A link in an answer that is still under way counts too. What cannot be saved now is there the next time.
            _ = self.core().store.save_words();
            let (finder, before) = (self.finds()?, round.links.clone());
            let look = tokio::task::spawn_blocking(move || {
                let links = open_ones(&finder, nova).and_then(|open| before.of(&finder, nova, &open));
                (Programs::of(&runs::Look::now(), &shells), links.ok())
            });
            let (programs, links) = loops::joined(look.await).unwrap_or_default();
            let mut core = self.core();
            // A window that came meanwhile has not said yet what was used there.
            if core.windows.values().any(|it| it.shows() && !it.tells_uses) {
                return Ok(Some(tick));
            }
            let needed = core.needed(self);
            let around = core.around(self, &needed, programs.as_ref(), links.as_ref());
            loops::held(self, "puts", String::new);
            let (_, news) = core.store.write(Keep::Disk, |w| {
                let slept = crate::lock(&self.unused.there).slept(w.now);
                if slept { Ok(vec![]) } else { put_away(w, &around, long, &found.may) }
            })?;
            self.after(&mut core, news);
            drop(core);
            self.look_at_jobs();
            if let (Some(programs), Some(links)) = (programs, links) {
                let until = now() + Ms::from(RAN) * tick.as_millis() as Ms;
                (round.ran, round.until, round.links, round.led) = (programs, until, links, true);
            }
        }
        if found.more.is_some() {
            return Ok(Some(tick));
        }
        let next = found.next.map_or(seldom, |at| Duration::from_millis((at - now()).max(0) as u64));
        Ok(Some(next.clamp(tick, seldom)))
    }
}

pub async fn keep(host: Arc<Host>) {
    let mut round = Round::default();
    loop {
        let chosen = host.unused.chosen.notified();
        loops::point(&host, "tidying");
        match host.puts_unused_away(&mut round).await {
            Ok(Some(wait)) => {
                crate::lock(&host.unused.there).waits(now(), wait.as_millis() as Ms);
                let _ = timeout(wait, chosen).await;
            }
            Ok(None) => chosen.await,
            // A full disk, say.
            Err(_) => tokio::time::sleep(host.limits.tick * SELDOM).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opened::Needed;
    use nova_model::{DoDraft, DraftId, Kind, Mark, Profile, Uses, Work, WorkspaceId};
    use nova_store::Store;
    use uuid::Uuid;

    #[test]
    fn somebody_is_there_for_ten_minutes_after_a_start_and_after_a_sleep() {
        let (mut it, mut now) = (There::default(), 1_000 * HOUR);
        let minutes = |it: &mut There, now: &mut Ms, count| {
            for _ in 0..count {
                *now += MINUTE;
                it.somebody(*now);
                it.looks(*now);
                it.next = Some(*now + MINUTE);
            }
        };
        it.somebody(now);
        minutes(&mut it, &mut now, 6);
        assert_eq!(it.left(), 4 * MINUTE);
        // They went for coffee: the computer is awake, and what they were there counts.
        for _ in 0..60 {
            now += MINUTE;
            it.looks(now);
            it.next = Some(now + MINUTE);
        }
        assert_eq!(it.left(), 4 * MINUTE);
        minutes(&mut it, &mut now, 5);
        assert_eq!(it.left(), 0);
        // Whoever was there goes, and it stays awake all night.
        for _ in 0..600 {
            now += MINUTE;
            it.looks(now);
            it.next = Some(now + MINUTE);
        }
        assert_eq!(it.left(), 0);
        // It slept.
        now += 8 * HOUR;
        it.looks(now);
        assert_eq!(it.left(), THERE);
        it.next = Some(now + MINUTE);
        minutes(&mut it, &mut now, 11);
        assert_eq!(it.left(), 0);
        // The clock is put back.
        now -= HOUR;
        it.looks(now);
        assert_eq!(it.left(), THERE);
    }

    struct World {
        store: Store,
        nova: ThingId,
        window: Uuid,
        open: Vec<ThingId>,
        /// By how much its clock is put on.
        ahead: Ms,
        _folder: tempfile::TempDir,
    }

    impl World {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let store = Store::open(&folder.path().join("nova.db")).unwrap();
            let (nova, window) = (ThingId::new(), Uuid::now_v7());
            let mut it = Self { store, nova, window, open: vec![], ahead: 0, _folder: folder };
            it.puts(nova, None, Kind::Thread { pick: None });
            let tidy = Tidy { hours: 12, ..Tidy::FIRST };
            it.write(|w| w.change_thing(nova, |it| it.tidy = Some(tidy)));
            it.write(|w| uses::count_anew(w, nova));
            it
        }

        fn write<T>(&mut self, does: impl FnOnce(&mut Write) -> Result<T>) -> T {
            let ahead = self.ahead;
            let does = |w: &mut Write| {
                w.now += ahead;
                does(w)
            };
            self.store.write(Keep::Soon, does).unwrap().0
        }

        fn puts(&mut self, id: ThingId, from: Option<ThingId>, kind: Kind) {
            self.write(|w| {
                let new = Thing::new(id, WorkspaceId::new(), kind, "One".into(), w.now);
                w.put_thing(Thing { from, mark: Mark::Seen, ..new })
            });
        }

        fn session(&mut self) -> ThingId {
            let id = ThingId::new();
            self.puts(id, None, Kind::Thread { pick: None });
            id
        }

        fn tells(&mut self, thing: ThingId, ago: Ms, first: bool) {
            let (nova, window) = (self.nova, self.window);
            self.write(|w| uses::note(w, nova, &Uses { window, things: vec![(thing, ago)], only_here: vec![] }, first));
        }

        fn row(&mut self, id: ThingId) -> Thing {
            self.write(|w| w.thing(id)).unwrap()
        }

        fn with_around<T>(&mut self, does: impl FnOnce(&mut Write, &Around) -> Result<T>) -> T {
            let (needed, programs, open) =
                (Needed::default(), Programs::default(), self.open.iter().copied().collect());
            let (nova, programs) = (self.nova, Some(&programs));
            let links = Links::default();
            let links = Some(&links);
            let around = Around {
                nova,
                needed: &needed,
                programs,
                links,
                open,
                pages: Default::default(),
                lent: Default::default(),
            };
            self.write(|w| does(w, &around))
        }

        fn looks(&mut self, behind: Option<ThingId>) -> Found {
            let all = open_ones(&self.store.finder().unwrap(), self.nova).unwrap();
            self.with_around(|w, around| look(w, around, &all, 12 * HOUR, behind))
        }

        fn goes(&mut self) -> Vec<ThingId> {
            let found = self.looks(None);
            self.with_around(|w, around| put_away(w, around, 12 * HOUR, &found.may))
        }
    }

    #[test]
    fn what_nobody_used_for_so_long_goes_and_says_that_it_went_by_itself() {
        let mut w = World::new();
        let one = w.session();
        w.ahead = 11 * HOUR;
        let two = w.session();
        assert_eq!(w.goes(), []);
        w.ahead = 13 * HOUR;
        assert_eq!(w.goes(), [one]);
        assert_eq!((w.row(one).settled, w.row(one).tidied, w.row(two).settled), (true, true, false));
        // The next one is due when it is old enough.
        let (next, at) = (w.looks(None).next, w.row(two).touched);
        assert_eq!(next, Some(at + 12 * HOUR));
        // The person brings it back.
        w.write(|w| w.change_thing(one, |it| it.pressed(false, 0)));
        assert_eq!((w.row(one).settled, w.row(one).tidied, w.row(one).by_itself), (false, false, false));
    }

    #[test]
    fn any_part_of_it_that_was_used_keeps_all_of_it() {
        let mut w = World::new();
        let own = w.session();
        let (helper, page) = (ThingId::new(), ThingId::new());
        w.puts(helper, Some(own), Kind::Thread { pick: None });
        let site = Kind::Page { url: "https://shop.example".into(), profile: Profile::Agents };
        w.puts(page, Some(helper), site);
        w.ahead = 13 * HOUR;
        w.tells(page, HOUR, false);
        assert_eq!(w.goes(), []);
        w.ahead = 25 * HOUR;
        assert_eq!(w.goes(), [own], "a helper goes with its session");
        // One that the person began from a page is one of theirs.
        let begun = ThingId::new();
        w.puts(begun, Some(page), Kind::Thread { pick: None });
        w.ahead = 38 * HOUR;
        assert_eq!(w.goes(), [begun]);
    }

    /// The press may come before or after what the window tells, or alone.
    #[test]
    fn whoever_brings_it_back_has_used_it() {
        let mut w = World::new();
        let one = w.session();
        w.ahead = 13 * HOUR;
        assert_eq!(w.goes(), [one]);
        w.ahead += HOUR;
        let (nova, press) = (w.nova, Act::Settle { id: one, settled: false, at: None });
        w.write(|w| perform(w, &press, Who::Me, nova, true, |_| true));
        assert_eq!((w.goes(), w.row(one).settled), (vec![], false));
        w.ahead += 13 * HOUR;
        assert_eq!(w.goes(), [one], "and then it is as any other");
    }

    /// Its session is on that computer, so it is not known here whether anybody uses that. It goes when that one says so.
    #[test]
    fn who_works_here_for_another_computer_does_not_go_by_itself() {
        let mut w = World::new();
        let (theirs, own) = (w.session(), w.session());
        let from = ThingId::new();
        w.write(|w| w.change_thing(theirs, |it| it.from = Some(from)));
        w.write(|w| {
            let owner = serde_json::json!({
                "host": nova_model::HostId::new(), "computer": "Mac", "by": from, "rights": nova_model::Rights::Reads,
                "names": {}
            });
            w.keep("afar owner", theirs.0, Some(&owner))
        });
        w.ahead = 13 * HOUR;
        assert_eq!(w.looks(None).may, [own]);
        assert_eq!(w.with_around(|w, around| put_away(w, around, 12 * HOUR, &[theirs, own])), [own]);
    }

    #[test]
    fn a_few_go_at_a_time_and_those_that_stay_hold_up_no_other() {
        let mut w = World::new();
        let all: Vec<_> = (0..70).map(|_| w.session()).collect();
        // The first sixty by their numbers are in front of somebody.
        let mut order = all.clone();
        order.sort_unstable();
        w.open = order[..60].to_vec();
        w.ahead = 13 * HOUR;
        let first = w.looks(None);
        assert_eq!((first.may.len(), first.more), (0, Some(order[49])));
        let second = w.looks(first.more);
        assert_eq!(second.may, order[60..63]);
        let mut left = 10;
        while left > 0 {
            let mut found = w.looks(None);
            while found.may.is_empty() {
                found = w.looks(Some(found.more.expect("not all were asked about")));
            }
            let gone = w.with_around(|w, around| put_away(w, around, 12 * HOUR, &found.may)).len();
            assert!((1..=FEW).contains(&gone));
            left -= gone;
        }
        assert_eq!((w.looks(Some(order[59])).may.len(), w.looks(Some(order[59])).more), (0, None));
    }

    #[test]
    fn what_happens_between_the_look_and_the_write_keeps_it() {
        let mut w = World::new();
        let [read, works, opened, goes]: [ThingId; 4] = std::array::from_fn(|_| w.session());
        w.ahead = 13 * HOUR;
        let may = vec![read, works, opened, goes];
        w.tells(read, 0, false);
        w.write(|w| w.change_thing(works, |it| it.mark = Mark::Working { work: Work::Think }));
        w.open = vec![opened];
        assert_eq!(w.with_around(|w, around| put_away(w, around, 12 * HOUR, &may)), [goes]);
    }

    #[test]
    fn what_would_have_held_it_brings_it_back() {
        let away = |w: &mut World| {
            let one = w.session();
            w.ahead += 13 * HOUR;
            assert_eq!(w.goes(), [one]);
            w.ahead += HOUR;
            one
        };
        let mut w = World::new();
        // Read three hours ago on a computer that was away until now.
        let one = away(&mut w);
        w.tells(one, 3 * HOUR, true);
        assert!(!w.row(one).settled);
        // That would not have held it.
        let mut w = World::new();
        let one = away(&mut w);
        w.tells(one, 13 * HOUR + 30 * MINUTE, true);
        assert!(w.row(one).settled);
        // Who opens it only looks what it was.
        w.tells(one, 0, false);
        assert!(w.row(one).settled);
        // Words that this computer has not, and words that come late.
        let (nova, window) = (w.nova, w.window);
        w.write(|w| uses::note(w, nova, &Uses { window, things: vec![], only_here: vec![one] }, false));
        assert!(!w.row(one).settled);
        let mut w = World::new();
        let one = away(&mut w);
        let draft = DoDraft {
            thing: one,
            draft: DraftId::new(),
            on: "Phone".into(),
            text: "And the prices?".into(),
            again: false,
            over: vec![],
            last: None,
        };
        let nova = w.nova;
        w.write(|w| perform(w, &Act::Draft(draft.clone()), Who::Me, nova, true, |_| true));
        assert!(!w.row(one).settled);
        // The person settled this one, or said that it is well so.
        let mut w = World::new();
        let one = away(&mut w);
        let nova = w.nova;
        let press = Act::Settle { id: one, settled: true, at: None };
        w.write(|w| perform(w, &press, Who::Me, nova, true, |_| true));
        assert_eq!((w.row(one).settled, w.row(one).tidied), (true, false));
        assert!(w.row(one).by_itself, "it says so for as long as it is settled");
        w.tells(one, 3 * HOUR, true);
        assert!(w.row(one).settled);
    }

    /// Hundreds of hours with sessions, their helpers, pages and terminals. Beside the engine this keeps its own list of when
    /// each was used and what is at work.
    #[test]
    fn in_a_storm_nothing_at_work_ever_goes_and_all_that_is_forgotten_does() {
        for seed in 1..=2u64 {
            let mut dice = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut luck = move |n: usize| {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                (dice % n as u64) as usize
            };
            let mut w = World::new();
            // The parts of each session, itself first, when one of them was used last, and which are at work.
            let mut all: Vec<(Vec<ThingId>, Ms, Vec<ThingId>)> = vec![];
            let (mut went, mut latest) = (0, 0);
            for _ in 0..400 {
                w.ahead += luck(3) as Ms * HOUR + luck(60) as Ms * MINUTE;
                match luck(30) {
                    // The computer slept for a night.
                    0 => w.ahead += 9 * HOUR,
                    // Its clock was wrong, and is put back. What was used in a time that is still to come was used until now.
                    1 => {
                        w.ahead -= luck(30) as Ms * HOUR;
                        all.iter_mut().for_each(|it| it.1 = it.1.min(w.ahead));
                    }
                    _ => {}
                }
                latest = latest.max(w.ahead);
                let now = w.ahead;
                if all.len() < 12 {
                    let own = w.session();
                    let mut parts = vec![own];
                    for _ in 0..luck(4) {
                        let (id, from) = (ThingId::new(), parts[0]);
                        let kind = match luck(3) {
                            0 => Kind::Thread { pick: None },
                            1 => Kind::Page { url: "https://shop.example".into(), profile: Profile::Agents },
                            _ => Kind::Terminal { shell: None },
                        };
                        w.puts(id, Some(from), kind);
                        parts.push(id);
                    }
                    all.push((parts, now, vec![]));
                }
                for _ in 0..luck(4) {
                    let at = luck(all.len());
                    let (parts, used, works) = &mut all[at];
                    let part = parts[luck(parts.len())];
                    let busy = Mark::Working { work: Work::Run };
                    match luck(3) {
                        0 => {
                            w.write(|w| w.change_thing(part, |it| it.mark = busy));
                            works.push(part);
                        }
                        1 if !works.is_empty() => {
                            for id in works.drain(..) {
                                w.write(|w| w.change_thing(id, |it| (it.mark, it.touched) = (Mark::Seen, w_now(now))));
                            }
                            *used = now;
                        }
                        _ => {
                            w.tells(part, 0, false);
                            *used = now;
                        }
                    }
                }
                for id in w.goes() {
                    let at = all.iter().position(|it| it.0[0] == id).expect("a session of the person");
                    let (_, used, works) = all.remove(at);
                    assert!(
                        works.is_empty() && now - used >= 12 * HOUR - MINUTE,
                        "seed {seed}: {works:?}, unused for {} h",
                        (now - used) / HOUR
                    );
                    went += 1;
                }
            }
            assert!(went > 20, "seed {seed}: only {went} went");
            // Nobody comes any more: all but those at work go.
            w.ahead = latest + 20 * HOUR;
            (0..10).for_each(|_| drop(w.goes()));
            for (parts, _, works) in all {
                let why = w.with_around(|w, around| Ok(stays(w, around, parts[0])));
                assert_eq!(w.row(parts[0]).settled, works.is_empty(), "seed {seed}: {why:?}");
            }
        }
    }

    /// The clock of the storm, on the clock of this computer.
    fn w_now(ahead: Ms) -> Ms {
        now() + ahead
    }
}
