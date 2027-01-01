//! When a thread worked, when it waited for the person, and until when the person put that away.

use crate::{Mark, Ms};
use serde::{Deserialize, Serialize};

pub const HOUR: Ms = 3_600_000;
/// So long the sums of the hours are kept: seven days, and the one that is cut by where a day begins.
const HOURS: i64 = 8 * 24;
/// So many stretches of the last hour are kept.
const MOST: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Times {
    /// Those of the last hour, the oldest first. Only the last may still go on.
    pub last: Vec<Stretch>,
    /// How long it worked in which hour since 1970, without what still goes on. Hours without work are left out.
    pub hours: Vec<(i64, Ms)>,
    /// The person sees to what it asks then. That ends with the asking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub later: Option<Ms>,
    /// When something last came of its work, to half a minute. Nothing while it rests.
    pub heard: Ms,
    /// When the turn began that goes on, and how long it waited for the person until now, what they still let it wait left
    /// out. Nothing while none does, and from an engine from before 0.0.13.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<(Ms, Ms)>,
}

/// So often it is written down that an agent still says something.
pub const BEAT: Ms = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stretch {
    pub from: Ms,
    /// Nothing while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Ms>,
    /// It waited for the person. Otherwise it worked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
}

impl Times {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The thread stands so from now on.
    pub fn note(&mut self, mark: &Mark, now: Ms) {
        let waits = match mark {
            Mark::Working { .. } => Some(false),
            Mark::Asks => Some(true),
            _ => None,
        };
        self.later = self.later.filter(|_| waits == Some(true));
        let goes_on = self.last.last().filter(|it| it.until.is_none()).map(|it| it.waits);
        if waits != goes_on {
            let waited = now - self.last.last().filter(|_| goes_on == Some(true)).map_or(now, |it| it.from);
            self.turn = waits.map(|_| self.turn.filter(|_| goes_on.is_some()).unwrap_or((now, 0)));
            self.turn.iter_mut().for_each(|it| it.1 += waited.max(0));
            self.end(now);
            self.heard = if waits.is_some() { now } else { 0 };
            self.last.extend(waits.map(|waits| Stretch { from: now, until: None, waits }));
        }
    }

    /// Another turn begins where one ended, and the thread stands as before.
    pub fn next_turn(&mut self, now: Ms) {
        self.turn = self.turn.map(|_| (now, 0));
    }

    /// How long the turn that goes on waited for the person until then, also when it still does.
    pub fn waited(&self, now: Ms) -> Ms {
        let still = self.last.last().filter(|it| it.until.is_none() && it.waits).map_or(0, |it| (now - it.from).max(0));
        self.turn.map_or(0, |it| it.1 + still)
    }

    /// Since when it works, as if it had never waited for the person: one clock for a turn, wherever that is said.
    pub fn works_since(&self) -> Option<Ms> {
        let goes = self.last.last().filter(|it| it.until.is_none() && !it.waits)?;
        Some(self.turn.map_or(goes.from, |(began, waited)| began + waited))
    }

    /// What goes on ended then. That may be a while ago, when nobody was there to say so.
    pub fn end(&mut self, at: Ms) {
        let Some(it) = self.last.last_mut().filter(|it| it.until.is_none()) else { return };
        let (from, until, waits) = (it.from, at.max(it.from), it.waits);
        it.until = Some(until);
        if !waits {
            for (hour, ms) in by_hour(from, until) {
                match self.hours.iter_mut().find(|it| it.0 == hour) {
                    Some(it) => it.1 += ms,
                    None => self.hours.push((hour, ms)),
                }
            }
        }
        self.hours.retain(|(hour, _)| *hour > until.div_euclid(HOUR) - HOURS);
        self.last.retain(|it| it.until.is_some_and(|end| end > it.from && end > until - HOUR));
        self.last.drain(..self.last.len().saturating_sub(MOST));
    }
}

/// The parts of this time that lie in each hour.
pub fn by_hour(from: Ms, until: Ms) -> impl Iterator<Item = (i64, Ms)> {
    // No more than are kept: a clock that was far off does not make it count for ever.
    let first = from.div_euclid(HOUR).max(until.div_euclid(HOUR) - HOURS);
    (first..=until.div_euclid(HOUR)).filter_map(move |hour| {
        let ms = until.min((hour + 1) * HOUR) - from.max(hour * HOUR);
        (ms > 0).then_some((hour, ms))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Work;

    const WORKS: Mark = Mark::Working { work: Work::Think };
    const MINUTE: Ms = 60_000;

    /// One clock for a turn: it stands while the person is asked, and begins anew with the next one.
    #[test]
    fn a_turn_counts_from_its_message_on_without_what_it_waited_for_the_person() {
        let mut it = Times::default();
        it.note(&WORKS, 1_000);
        assert_eq!((it.works_since(), it.waited(3_000)), (Some(1_000), 0));
        it.note(&Mark::Asks, 3_000);
        assert_eq!((it.works_since(), it.waited(9 * HOUR)), (None, 9 * HOUR - 3_000), "it still waits");
        it.note(&WORKS, 9 * HOUR);
        assert_eq!(it.works_since(), Some(9 * HOUR - 2_000), "two seconds of work are behind it");
        it.next_turn(10 * HOUR);
        assert_eq!((it.works_since(), it.waited(10 * HOUR)), (Some(10 * HOUR), 0));
        it.note(&Mark::Fresh, 11 * HOUR);
        assert_eq!((it.turn, it.works_since()), (None, None));
    }

    #[test]
    fn work_and_waiting_are_kept_apart_and_only_work_is_summed() {
        let mut it = Times::default();
        let start = 100 * HOUR + 50 * MINUTE;
        it.note(&WORKS, start);
        // Another kind of work is the same stretch.
        it.note(&Mark::Working { work: Work::Run }, start + MINUTE);
        it.note(&Mark::Asks, start + 20 * MINUTE);
        it.note(&WORKS, start + 25 * MINUTE);
        it.note(&Mark::Fresh, start + 30 * MINUTE);
        it.note(&Mark::Seen, start + 31 * MINUTE);
        let all: Vec<_> =
            it.last.iter().map(|s| ((s.from - start) / MINUTE, (s.until.unwrap() - start) / MINUTE, s.waits)).collect();
        assert_eq!(all, [(0, 20, false), (20, 25, true), (25, 30, false)]);
        assert_eq!(it.hours, [(100, 10 * MINUTE), (101, 15 * MINUTE)]);
    }

    #[test]
    fn what_was_put_away_is_forgotten_with_the_question() {
        let mut it = Times::default();
        it.note(&Mark::Asks, 1);
        it.later = Some(HOUR);
        it.note(&Mark::Asks, 2);
        assert_eq!(it.later, Some(HOUR), "it still asks");
        it.note(&WORKS, 3);
        it.note(&Mark::Asks, 4);
        assert_eq!(it.later, None, "this is another question");
    }

    #[test]
    fn what_is_long_over_is_let_go() {
        let mut it = Times::default();
        for n in 0..400 {
            it.note(&WORKS, n * HOUR);
            it.note(&Mark::Seen, n * HOUR + MINUTE);
        }
        assert_eq!(it.hours.len() as i64, HOURS);
        assert_eq!(it.last.len(), 1, "{:?}", it.last);
        for n in 0..500 {
            it.note(&WORKS, 400 * HOUR + n * 1_000);
            it.note(&Mark::Seen, 400 * HOUR + n * 1_000 + 500);
        }
        assert_eq!(it.last.len(), MOST);
    }

    #[test]
    fn a_clock_that_goes_back_takes_nothing_away() {
        let mut it = Times::default();
        it.note(&WORKS, 10 * HOUR);
        it.note(&Mark::Seen, 9 * HOUR);
        assert!(it.is_empty(), "{it:?}");
    }
}
