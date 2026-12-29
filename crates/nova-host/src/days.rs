//! Until when something holds that ends by itself: the last day of it, as the person's calendar has it.

use crate::routines::clock;
use chrono::{Datelike, Duration, NaiveDate};
use nova_model::Ms;

/// 1 January 1970, counted from the first day of the first year.
const FIRST: i32 = 719_163;

/// The end of this day, written as `2027-01-10`. Nothing when that is no day, or when it is over.
pub fn end(day: &str, now: Ms) -> Option<Ms> {
    let day = NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d").ok()?;
    let next = i64::from(day.num_days_from_ce() - FIRST) + 1;
    Some(clock::moment(next, 0, &clock::here)).filter(|end| *end > now)
}

/// The last day before this moment, as one says it.
pub fn last(until: Ms) -> String {
    says(until - 1, "%-d %B %Y")
}

/// For a question to a model: `Tuesday 2026-12-29`.
pub fn today(now: Ms) -> String {
    says(now, "%A %Y-%m-%d")
}

fn says(at: Ms, how: &str) -> String {
    let first = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap_or_default();
    let day = Duration::try_days(clock::day(at, &clock::here)).and_then(|days| first.checked_add_signed(days));
    day.unwrap_or_default().format(how).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_ends_when_the_next_one_begins_here() {
        let now = clock::moment(20_000, 12 * 60, &clock::here);
        let (date, day) = (says(now, "%Y-%m-%d"), 86_400_000);
        assert_eq!(date, "2024-10-04");
        let until = end(&date, now).unwrap();
        assert!(until > now && until - now <= day, "today still holds until midnight");
        assert_eq!(last(until), "4 October 2024");
        assert!(today(now).starts_with("Friday 2024"));
        for not in ["2024-10-03", "2024-02-30", "tomorrow", "", "4 October 2024", "999999-01-01"] {
            assert_eq!(end(not, now), None, "{not}");
        }
    }
}
