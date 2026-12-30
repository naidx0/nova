//! When a routine is due. The day of the person counts, not that of the world, and each day counts once: also when the
//! clock is put back, when summer begins or ends, and when the computer slept.

use chrono::{Local, TimeZone};
use nova_model::{Ms, routines::When};

const DAY: i64 = 86_400;
const MINUTE: Ms = 60_000;
/// So far back is looked for the last time that was missed.
const BACK: Ms = 9 * DAY * 1000;

/// By how many seconds the clock on the wall is ahead of the world's at this moment.
pub type Wall<'a> = &'a dyn Fn(Ms) -> i64;

/// Where this computer is.
pub fn here(at: Ms) -> i64 {
    Local.timestamp_millis_opt(at).single().map_or(0, |t| i64::from(t.offset().local_minus_utc()))
}

/// The day on the wall, counted from 1970.
pub fn day(at: Ms, wall: Wall) -> i64 {
    (at.div_euclid(1000) + wall(at)).div_euclid(DAY)
}

/// The minute of the day on the wall.
pub fn minute(at: Ms, wall: Wall) -> u16 {
    ((at.div_euclid(1000) + wall(at)).rem_euclid(DAY) / 60) as u16
}

/// The moment when the wall says so. A time that is there twice is meant the first time, one that is left out comes
/// as much later as was left out.
pub fn moment(day: i64, minute: u16, wall: Wall) -> Ms {
    let says = day * DAY + i64::from(minute) * 60;
    let (before, after) = (wall((says - DAY) * 1000), wall((says + DAY) * 1000));
    let fits = |ahead: i64| wall((says - ahead) * 1000) == ahead;
    let ahead = if !fits(before) && fits(after) { after } else { before };
    (says - ahead) * 1000
}

/// A time on the wall: its day, and the minute of that.
pub type Slot = (i64, u16);

/// Which of its times this one is. A time that the clock leaves out comes later than it says.
pub fn slot(when: &When, due: Ms, wall: Wall) -> Option<Slot> {
    let (day, times) = (day(due, wall), when.times());
    times.iter().find(|it| moment(day, **it, wall) == due).or(times.first()).map(|it| (day, *it))
}

/// The next time after this one, but none that is done.
pub fn next(when: &When, after: Ms, done: &[Slot], wall: Wall) -> Option<Ms> {
    match when {
        When::Every { minutes } => Some(after + Ms::from(*minutes) * MINUTE),
        When::At { days, .. } => {
            let (today, times) = (day(after, wall), when.times());
            // 1970 began on a Thursday.
            let fits = |day: &i64| days.is_empty() || days.contains(&((day + 3).rem_euclid(7) as u8));
            let all = (today..).take(done.len() * 7 + 8).filter(fits);
            let mut open = all.flat_map(|day| times.iter().map(move |it| (day, *it))).filter(|it| !done.contains(it));
            open.find_map(|(day, minute)| Some(moment(day, minute, wall)).filter(|at| *at > after))
        }
        When::Red | When::Review | When::Unknown(_) => None,
    }
}

/// It was due at `due`, and now is later. The last time that it should have been, and how many before that were missed.
pub fn last(when: &When, due: Ms, now: Ms, done: &[Slot], wall: Wall) -> (Ms, u32) {
    if let When::Every { minutes } = when {
        let missed = (now - due) / (Ms::from(*minutes) * MINUTE).max(1);
        return (due + missed * Ms::from(*minutes) * MINUTE, missed.try_into().unwrap_or(u32::MAX));
    }
    let (mut at, mut missed) = (due, 0);
    if now - due > BACK {
        (at, missed) = (next(when, now - BACK, done, wall).filter(|at| *at <= now).unwrap_or(due), 1);
    }
    while let Some(later) = next(when, at, done, wall).filter(|later| *later <= now) {
        (at, missed) = (later, missed + 1);
    }
    (at, missed)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const HOUR: Ms = 3_600_000;
    /// 27 March 2027, 00:00 in the world.
    const MARCH: Ms = 1_806_105_600_000;
    const SPRING: Ms = MARCH + 25 * HOUR;
    /// 30 October 2027, 00:00.
    const OCTOBER: Ms = 1_824_854_400_000;
    const AUTUMN: Ms = OCTOBER + 25 * HOUR;

    /// Middle Europe in 2027.
    fn wall(at: Ms) -> i64 {
        if (SPRING..AUTUMN).contains(&at) { 7200 } else { 3600 }
    }

    fn at(minute: u16) -> When {
        When::at(vec![], vec![minute]).unwrap()
    }

    /// Every time that it runs from then on, with the days that are done remembered.
    fn runs(when: &When, mut from: Ms, count: usize) -> Vec<Ms> {
        let mut done = vec![];
        let mut one = || {
            from = next(when, from, &done, &wall).unwrap();
            done.push(slot(when, from, &wall).unwrap());
            from
        };
        (0..count).map(|_| one()).collect()
    }

    #[test]
    fn eight_is_eight_on_the_wall_in_summer_and_in_winter() {
        let all = runs(&at(480), MARCH, 3);
        assert_eq!(all, [MARCH + 7 * HOUR, MARCH + 30 * HOUR, MARCH + 54 * HOUR]);
        assert!(all.iter().all(|at| minute(*at, &wall) == 480));
        assert_eq!(runs(&at(480), OCTOBER, 2), [OCTOBER + 6 * HOUR, OCTOBER + 31 * HOUR]);
    }

    #[test]
    fn a_time_that_is_left_out_or_there_twice_comes_once() {
        // 02:30 is not there on 28 March: then it is 03:30.
        assert_eq!(runs(&at(150), MARCH + 2 * HOUR, 2), [SPRING + HOUR / 2, MARCH + 48 * HOUR + HOUR / 2]);
        // And on 31 October it is there twice: the first counts.
        assert_eq!(runs(&at(150), OCTOBER + 2 * HOUR, 2), [AUTUMN - HOUR / 2, OCTOBER + 49 * HOUR + HOUR / 2]);
    }

    #[test]
    fn a_clock_that_is_put_back_does_not_bring_a_day_again() {
        let today = day(MARCH, &wall);
        // At nine, after the run of today, the clock says seven again, or it is two days ago.
        assert_eq!(next(&at(480), MARCH + 6 * HOUR, &[(today, 480)], &wall), Some(MARCH + 30 * HOUR));
        assert_eq!(next(&at(480), MARCH - 48 * HOUR, &[(today, 480)], &wall), Some(MARCH - 41 * HOUR));
        let far: Vec<Slot> = (today - 20..=today).map(|day| (day, 480)).collect();
        assert_eq!(next(&at(480), MARCH - 480 * HOUR, &far, &wall), Some(MARCH + 30 * HOUR));
    }

    #[test]
    fn each_of_several_times_comes_once_a_day() {
        let twice = When::at(vec![], vec![1020, 540]).unwrap();
        let [nine, five] = [8, 16].map(|it| MARCH + it * HOUR);
        // Summer begins that night.
        assert_eq!(runs(&twice, MARCH, 4), [nine, five, nine + 23 * HOUR, five + 23 * HOUR]);
        let today = day(MARCH, &wall);
        assert_eq!(slot(&twice, five, &wall), Some((today, 1020)));
        // The clock is put back after both, and after the first.
        assert_eq!(next(&twice, MARCH, &[(today, 540), (today, 1020)], &wall), Some(nine + 23 * HOUR));
        assert_eq!(next(&twice, MARCH, &[(today, 540)], &wall), Some(five));
        assert_eq!(last(&twice, nine, five + HOUR, &[], &wall), (five, 1));
    }

    #[test]
    fn of_all_that_was_missed_only_the_last_counts() {
        let first = MARCH + 7 * HOUR;
        assert_eq!(last(&at(480), first, first + 1, &[], &wall), (first, 0));
        assert_eq!(last(&at(480), first, MARCH + 80 * HOUR, &[], &wall), (MARCH + 78 * HOUR, 3));
        let every = When::Every { minutes: 60 };
        assert_eq!(last(&every, first, first + 4 * HOUR + 5, &[], &wall), (first + 4 * HOUR, 4));
        // After two years it does not count each day.
        assert!(last(&at(480), first, first + 17_520 * HOUR, &[], &wall).0 > first + 17_490 * HOUR);
        // 1 March 2027 is a Monday, so is the 29th.
        let mondays = When::at(vec![0], vec![480]).unwrap();
        assert_eq!(next(&mondays, MARCH, &[], &wall), Some(MARCH + 54 * HOUR));
    }
}
