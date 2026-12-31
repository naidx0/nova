//! Which of the person's sleeping tabs are put away: their programs end, and they load again at the same place. What stands
//! beside a talk goes a while after the talk is out of sight. Those of the bar go after half an hour, and before that when they
//! hold more than a quarter of all memory asleep, also while enough is free. The three tabs used last stay.

use std::time::{Duration, Instant};

/// How much of its memory the computer has free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Free {
    /// A quarter or more.
    Enough,
    Little,
    /// The system itself says that it is running out.
    Critical,
}

/// The memory of the computer, all of it in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub all: u64,
    pub free: Free,
}

/// Those of the bar used last are there whatever they weigh: people go to and fro between a few.
const LAST: usize = 3;
/// So long after its talk went out of sight a page beside it is put away, and so long while little memory is free.
const ASIDE: Duration = Duration::from_secs(600);
const ASIDE_WITH_LITTLE: Duration = Duration::from_secs(300);
/// After so long asleep the engine has said what a page weighs, if it can.
const SAID: Duration = Duration::from_secs(30);
/// So long out of sight one of the bar is put away, except for those used last.
pub const ALONE: Duration = Duration::from_secs(1_800);
/// So many times as long where somebody did something: a seat, a day in a calendar or a film in the middle stands in no field.
const DID: u32 = 4;
const BREATH: Duration = Duration::from_secs(5);
/// What measures cannot wait so long, and says how many seconds it gives.
pub fn alone() -> Duration {
    #[cfg(any(feature = "door", debug_assertions))]
    if let Some(time) = std::env::var("NOVA_PAGES_AWAY").ok().and_then(|it| it.parse().ok()) {
        return Duration::from_secs(time);
    }
    ALONE
}

/// What one weighs when the engine cannot say it, in bytes.
const UNKNOWN: u64 = 200 << 20;

/// One of the person's tabs.
pub struct Slept {
    pub used: Instant,
    /// Since when it sleeps, if it does and could load again as it is. One that is awake, or in which somebody wrote, never goes
    /// and is one of those used last all the same.
    pub asleep: Option<Instant>,
    /// Its window and its tab there. Two pages side by side are one tab. None: nobody said it.
    pub tab: Option<(usize, u64)>,
    /// None: the engine has not said it yet.
    pub weighs: Option<u64>,
    /// It is pinned, or stands in the window though nobody sees that now.
    pub stays: bool,
    /// A hand pressed or typed in what stands there now.
    pub did: bool,
    /// Since when the talk beside which it stands is out of sight.
    pub aside: Option<Instant>,
}

/// The one that is put away now, by its place in the list. After it the memory is asked again. `alone`: so long out of sight
/// one of the bar stays.
pub fn goes(tabs: &[Slept], memory: Memory, alone: Duration, now: Instant) -> Option<usize> {
    let in_bar = |at: &usize| tabs[*at].aside.is_none();
    let one_tab = |a: usize, b: usize| a == b || tabs[a].tab.is_some() && tabs[a].tab == tabs[b].tab;
    let mut all: Vec<_> = (0..tabs.len()).collect();
    // Those beside a talk first, and then the ones used longest ago.
    all.sort_by_key(|at| (in_bar(at), tabs[*at].used));
    if memory.free == Free::Critical {
        // With each of them the system may have enough again. The last one stays.
        all.retain(|at| tabs[*at].asleep.is_some());
        all.pop();
        return all.first().copied();
    }
    let rests = if memory.free == Free::Enough { ASIDE } else { ASIDE_WITH_LITTLE };
    let mut last: Vec<usize> = vec![];
    for at in all.iter().copied().filter(in_bar).rev() {
        if last.len() < LAST && !last.iter().any(|it| one_tab(*it, at)) {
            last.push(at);
        }
    }
    let asleep = tabs.iter().filter(|tab| tab.aside.is_none() && tab.asleep.is_some());
    let weigh: u64 = asleep.filter_map(|tab| tab.weighs).sum();
    // Where only something was read goes before all others.
    all.sort_by_key(|at| in_bar(at) && tabs[*at].did);
    all.into_iter().find(|at| {
        let tab = &tabs[*at];
        let Some(slept) = tab.asleep else { return false };
        let alone = if tab.did { alone * DID } else { alone };
        if let Some(since) = tab.aside {
            let rests = if tab.did { alone } else { rests };
            return !tab.stays && now.saturating_duration_since(since) >= rests;
        }
        // What played out of sight until now, or was read by an agent, was not alone.
        let long = now.saturating_duration_since(tab.used.max(slept)) >= alone;
        !tab.stays && (long || weigh > memory.all / 4) && !last.iter().any(|it| one_tab(*it, *at))
    })
}

/// Whether the same comes from its address again. What a page made itself (`blob:`, `data:`) has none, and `about:blank` has
/// nothing.
pub fn loads_again(address: &str) -> bool {
    let begins = |with: &str| address.get(..with.len()).is_some_and(|it| it.eq_ignore_ascii_case(with));
    ["https:", "http:", "file:"].into_iter().any(begins) && !crate::shut::is_shut(address)
}

/// How long the next one waits after the last one went. A system that runs out needs a moment to say that it has enough.
pub fn waits(memory: Memory, last: Option<Instant>) -> Duration {
    let went = last.filter(|_| memory.free == Free::Critical).map(|at| BREATH.saturating_sub(at.elapsed()));
    went.unwrap_or_default()
}

/// `asleep`: for how long. An engine that is too old never says what a page weighs.
pub fn weight(said: u64, asleep: Duration) -> Option<u64> {
    match said {
        0 => (asleep >= SAID).then_some(UNKNOWN),
        said => Some(said),
    }
}

/// The window reads no picture that is wider or higher.
const SIDE: f64 = 4096.0;

/// So many bytes all of those pictures may have: a hundred tabs on Windows, thirty on a large screen of a Mac.
const LOOKS: usize = 16 << 20;

/// How much smaller a picture of so many dots is taken.
pub fn fits(wide: f64, high: f64) -> f64 {
    // The engine takes each part of a dot for a whole one.
    let most = wide.max(high);
    if most <= SIDE { 1.0 } else { (SIDE - 1.0) / most }
}

/// Of what one saw last, all tabs together: which go. `all`: since when, and how many bytes.
pub fn too_many(all: &[(Instant, usize)]) -> Vec<usize> {
    let mut left: usize = all.iter().map(|it| it.1).sum();
    let mut oldest: Vec<_> = (0..all.len()).collect();
    oldest.sort_by_key(|at| all[*at].0);
    oldest.retain(|at| {
        let goes = left > LOOKS;
        left -= if goes { all[*at].1 } else { 0 };
        goes
    });
    oldest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_no_larger_than_the_window_reads_and_keeps_its_shape() {
        for (wide, high) in [(1600.0, 1000.0), (4096.0, 2000.0), (4600.0, 2600.0), (3000.0, 7680.0)] {
            let by = fits(wide, high);
            // The engine takes each part of a dot for a whole one.
            assert!((wide * by).ceil() <= SIDE && (high * by).ceil() <= SIDE, "{wide} by {high}: {by}");
            assert!(by == 1.0 || (wide * by).max(high * by) > SIDE - 8.0, "{wide} by {high}: {by}");
            assert_eq!(by == 1.0, wide <= SIDE && high <= SIDE);
        }
    }

    /// The one that nobody saw for longest goes first, and only as many as have to.
    #[test]
    fn all_pictures_together_have_a_limit() {
        let now = now();
        let ago = |minutes: u64| now - Duration::from_secs(60 * minutes);
        let mb = 1 << 20;
        assert_eq!(too_many(&[(ago(3), 8 * mb), (ago(1), 8 * mb)]), [0; 0], "just enough room");
        assert_eq!(too_many(&[(ago(1), 6 * mb), (ago(3), 6 * mb), (ago(2), 6 * mb)]), [1]);
        assert_eq!(too_many(&[(ago(1), 9 * mb), (ago(3), 5 * mb), (ago(2), 9 * mb)]), [1, 2]);
        assert_eq!(too_many(&(0..300).map(|n| (ago(n), mb / 2)).collect::<Vec<_>>()).len(), 268);
    }

    const GB: u64 = 1 << 30;

    /// So many tabs of 300 MB in the bar, the first one used longest ago, a minute apart.
    fn tabs(many: u64, now: Instant) -> Vec<Slept> {
        let used = |n| now - Duration::from_secs(60 * (many - n));
        (0..many)
            .map(|n| Slept {
                used: used(n),
                asleep: Some(used(n)),
                tab: None,
                weighs: Some(300 << 20),
                stays: false,
                did: false,
                aside: None,
            })
            .collect()
    }

    /// All that go, one after the other, by their places at the beginning.
    fn goes(tabs: &[Slept], memory: Memory, now: Instant) -> Vec<usize> {
        let mut left: Vec<_> = (0..tabs.len()).collect();
        let mut gone = vec![];
        loop {
            let there: Vec<_> = left.iter().map(|at| Slept { ..tabs[*at] }).collect();
            let Some(at) = super::goes(&there, memory, ALONE, now) else { return gone };
            gone.push(left.remove(at));
        }
    }

    fn of(all: u64, free: Free) -> Memory {
        Memory { all: all * GB, free }
    }

    /// Late enough to look back a day, however short the computer runs.
    fn now() -> Instant {
        Instant::now() + Duration::from_secs(86_400)
    }

    #[test]
    fn those_of_the_bar_may_weigh_a_quarter_of_the_memory() {
        let now = now();
        for (all, gone) in [(24, 0), (16, 0), (8, 4), (4, 7)] {
            for free in [Free::Enough, Free::Little] {
                let goes = goes(&tabs(10, now), of(all, free), now);
                assert_eq!(goes, (0..gone).collect::<Vec<_>>(), "{all} GB, {free:?}");
            }
        }
    }

    /// So many of the bar, all out of sight for this long.
    fn unseen(many: u64, long: Duration, now: Instant) -> Vec<Slept> {
        let mut all = tabs(many, now);
        all.iter_mut().for_each(|tab| (tab.used, tab.asleep) = (now - long, Some(now - long)));
        all
    }

    #[test]
    fn half_an_hour_out_of_sight_puts_those_of_the_bar_away_but_for_the_last_three() {
        let (now, half) = (now(), Duration::from_secs(1_800));
        for free in [Free::Enough, Free::Little] {
            let early = unseen(5, half - Duration::from_secs(1), now);
            assert_eq!(goes(&early, of(24, free), now), [0usize; 0], "{free:?}");
            // The one in front is one of the three.
            let mut all = unseen(5, half, now);
            (all[4].used, all[4].stays) = (now, true);
            assert_eq!(goes(&all, of(24, free), now).len(), 2, "{free:?}");
            // However little they weigh.
            all.iter_mut().for_each(|tab| tab.weighs = Some(1));
            assert_eq!(goes(&all, of(24, free), now).len(), 2, "{free:?}");
            assert_eq!(goes(&all[2..], of(24, free), now), [0usize; 0], "{free:?}");
        }
    }

    /// A seat that somebody chose outlives a break. Where it is about memory it goes after those that were only read.
    #[test]
    fn where_somebody_did_something_it_waits_two_hours() {
        let (now, hour) = (now(), Duration::from_secs(3_600));
        for (long, gone) in
            [(hour / 2, vec![0, 2]), (hour * 2 - Duration::from_secs(1), vec![0, 2]), (hour * 2, vec![0, 1, 2])]
        {
            let mut all = unseen(6, long, now);
            all[1].did = true;
            let mut goes = goes(&all, of(24, Free::Enough), now);
            goes.sort_unstable();
            assert_eq!(goes, gone, "{long:?}");
        }
        let mut all = unseen(6, Duration::from_secs(60), now);
        all[0].did = true;
        assert_eq!(goes(&all, of(4, Free::Enough), now), [1, 2, 0], "for memory");
        // Beside a talk too.
        let mut one = unseen(1, hour, now);
        one[0].aside = Some(now - hour);
        assert_eq!(goes(&one, of(24, Free::Enough), now), [0]);
        one[0].did = true;
        assert_eq!(goes(&one, of(24, Free::Enough), now), [0usize; 0]);
        one[0].aside = Some(now - hour * 2);
        assert_eq!(goes(&one, of(24, Free::Enough), now), [0]);
    }

    #[test]
    fn only_what_has_an_address_of_its_own_loads_again() {
        for there in ["https://example.org/a", "HTTP://example.org", "file:///tmp/a.html"] {
            assert!(loads_again(there), "{there}");
        }
        for none in ["", "about:blank", "blob:https://example.org/4711", "data:text/html,a", "edge://settings", "h"] {
            assert!(!loads_again(none), "{none}");
        }
    }

    /// The page in sight is awake, and going to and fro between it and two others takes no time.
    #[test]
    fn one_that_is_awake_is_one_of_the_three_and_never_goes() {
        let now = now();
        let mut all = unseen(5, Duration::from_secs(2_000), now);
        (all[4].used, all[4].asleep) = (now, None);
        // One with words in it, that nobody looked at for the longest time.
        (all[0].used, all[0].asleep) = (now - Duration::from_secs(9_000), None);
        for free in [Free::Enough, Free::Little] {
            assert_eq!(goes(&all, of(24, free), now), [1], "{free:?}");
            assert_eq!(goes(&all, of(0, free), now), [1], "{free:?}");
        }
        // The last one that sleeps stays also when the system runs out.
        assert_eq!(goes(&all, of(24, Free::Critical), now), [1, 2]);
    }

    /// It played out of sight for an hour, and ended just now.
    #[test]
    fn one_that_was_busy_until_now_has_its_half_hour_from_now() {
        let now = now();
        let mut all = unseen(4, Duration::from_secs(3_600), now);
        all[0].asleep = Some(now - Duration::from_secs(1_799));
        assert_eq!(goes(&all, of(24, Free::Enough), now), [0usize; 0]);
        all[0].asleep = Some(now - Duration::from_secs(1_800));
        assert_eq!(goes(&all, of(24, Free::Enough), now), [0]);
    }

    #[test]
    fn no_time_puts_one_away_that_is_pinned_or_stands_in_the_window() {
        let now = now();
        let mut all = unseen(6, Duration::from_secs(80_000), now);
        (all[0].stays, all[1].stays) = (true, true);
        let gone = goes(&all, of(24, Free::Enough), now);
        assert!(!gone.is_empty() && !gone.contains(&0) && !gone.contains(&1), "{gone:?}");
    }

    /// Two windows, and in each a tab of the same number with two pages.
    #[test]
    fn of_all_windows_together_three_tabs_stay_and_two_pages_side_by_side_are_one_of_them() {
        let now = now();
        let mut all = tabs(8, now);
        for tab in &mut all {
            tab.used -= Duration::from_secs(1_800);
            tab.asleep = Some(tab.used);
        }
        (all[6].tab, all[7].tab) = (Some((1, 7)), Some((1, 7)));
        (all[4].tab, all[5].tab) = (Some((2, 7)), Some((2, 7)));
        assert_eq!(goes(&all, of(24, Free::Enough), now), [0, 1, 2]);
    }

    #[test]
    fn the_three_used_last_stay_whatever_they_weigh() {
        let now = now();
        let mut all = tabs(5, now);
        all.iter_mut().for_each(|tab| tab.weighs = Some(4 * GB));
        // Used last, though it stands first.
        all[0].used = now;
        assert_eq!(goes(&all, of(8, Free::Little), now), [1, 2]);
        assert_eq!(goes(&all[..3], of(8, Free::Little), now), [0usize; 0]);
    }

    #[test]
    fn two_pages_side_by_side_are_one_tab() {
        let now = now();
        let mut all = tabs(6, now);
        // The one used last has two of them, and so has one of another window with the same number.
        (all[2].tab, all[5].tab) = (Some((1, 7)), Some((1, 7)));
        (all[0].tab, all[1].tab) = (Some((2, 7)), Some((2, 7)));
        assert_eq!(goes(&all, of(0, Free::Little), now), [0, 1]);
    }

    /// Ten links from a page beside a talk: nine lie behind the last one, which stands beside another page.
    #[test]
    fn those_behind_one_another_go_and_the_pair_in_front_is_one_tab() {
        let now = now();
        let mut all = tabs(10, now);
        (all[8].tab, all[9].tab) = (Some((1, 7)), Some((1, 7)));
        assert_eq!(goes(&all, of(4, Free::Enough), now), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn one_that_is_pinned_or_stands_in_the_window_stays() {
        let now = now();
        let mut all = tabs(6, now);
        all[0].stays = true;
        assert_eq!(goes(&all, of(0, Free::Little), now), [1, 2]);
        all[0].aside = Some(now - ASIDE);
        assert_eq!(goes(&all, of(0, Free::Little), now), [1, 2]);
    }

    #[test]
    fn one_beside_a_talk_goes_a_while_after_the_talk_is_out_of_sight() {
        let now = now();
        let mut all = tabs(2, now);
        for (free, rests) in [(Free::Enough, ASIDE), (Free::Little, ASIDE_WITH_LITTLE)] {
            all[1].aside = Some(now - rests + Duration::from_secs(1));
            assert_eq!(goes(&all, of(24, free), now), [0usize; 0], "{free:?}");
            all[1].aside = Some(now - rests);
            assert_eq!(goes(&all, of(24, free), now), [1], "{free:?}");
        }
    }

    #[test]
    fn when_the_system_runs_out_they_go_one_by_one_and_the_last_one_never() {
        let now = now();
        let mut all = tabs(4, now);
        all[0].stays = true;
        all[2].aside = Some(now);
        let mut gone = vec![];
        while let Some(at) = super::goes(&all, of(24, Free::Critical), ALONE, now) {
            let it = all.remove(at);
            gone.push((it.aside.is_some(), it.stays));
        }
        assert_eq!((gone, all.len()), (vec![(true, false), (false, true), (false, false)], 1));
    }

    #[test]
    fn a_weight_that_nobody_said_counts_after_a_while() {
        assert_eq!(weight(0, Duration::from_secs(1)), None);
        assert_eq!(weight(0, Duration::from_secs(60)), Some(UNKNOWN));
        assert_eq!(weight(7, Duration::ZERO), Some(7));
    }
}
