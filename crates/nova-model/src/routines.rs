//! What Nova does by itself: a sentence of the person, and when. Each run is a thread that can be read afterwards.

use crate::{DecisionId, Ms, Pick, Rev, RoutineId, ThingId, WorkspaceId, begins_large, first_name};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// So often a day and so many minutes a run, as long as the person says nothing else.
pub const A_DAY: u32 = 20;
pub const MINUTES: u32 = 30;
/// What there is to say to somebody whose words have no time in them.
pub const SAY_WHEN: &str =
    "Enter a time, like: every day at 8:00 and 17:00, Mondays at 9:30, every 15 minutes, when a check fails.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    pub id: RoutineId,
    pub rev: Rev,
    /// What it is called in a list: "Gmail check". Empty when nobody gave it a name, see `called`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// What to do, as the person says it.
    pub what: String,
    pub when: When,
    /// The project it works in. Nothing: Nova's own folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<WorkspaceId>,
    pub a_day: u32,
    pub minutes: u32,
    /// Who does it. Nothing: Nova takes the smallest model there is when it comes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
    /// The person said so, and Nova takes no other one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub chosen: bool,
    /// Its runs read pages of the web, with the sign-ins of the person. Only the person says so. An engine or a window from
    /// before this says nothing, and then they open none.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub as_you: bool,
    /// It does nothing, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<Paused>,
    /// When it is due next. Nothing for what waits for something to happen, and while it is paused.
    pub next: Option<Ms>,
    /// The newest first, and only the last few. Older ones are still threads.
    pub runs: Vec<Run>,
    /// How often it went wrong since it last went well.
    #[serde(default)]
    pub wrong: u32,
    /// The day of its last run, counted from 1970 where the computer is, and how many there were on it.
    #[serde(default)]
    pub today: (i64, u32),
    pub made: Ms,
}

impl RoutineId {
    /// The card that asks what becomes of it once it went wrong too often.
    pub fn stuck(self) -> DecisionId {
        DecisionId(uuid::Uuid::new_v5(&self.0, b"stuck"))
    }

    /// The one that says that a run went wrong, while it goes on.
    pub fn went_wrong(self) -> DecisionId {
        DecisionId(uuid::Uuid::new_v5(&self.0, b"wrong"))
    }
}

impl Routine {
    /// A new one, that may do as much as any before somebody changes that.
    pub fn new(id: RoutineId, what: String, when: When, project: Option<WorkspaceId>, made: Ms) -> Self {
        Self {
            id,
            rev: 0,
            name: String::new(),
            what,
            when,
            project,
            a_day: A_DAY,
            minutes: MINUTES,
            pick: None,
            chosen: false,
            as_you: false,
            paused: None,
            next: None,
            runs: vec![],
            wrong: 0,
            today: (0, 0),
            made,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paused {
    ByYou,
    /// Too often in a row, and what it said the last time.
    WentWrong(String),
}

/// One time that it was due.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// The thread, when it came to one.
    pub thing: Option<ThingId>,
    pub at: Ms,
    /// When it should have been, if that is much earlier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub late: Option<Ms>,
    /// The day it was for. The same time of a day never comes twice, whatever the clock does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<i64>,
    /// The minute of that day, when it has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minute: Option<u16>,
    /// Who did it, how long that one worked, and what it cost in millionths of a dollar where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Pick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<Ms>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<u64>,
    pub came: Came,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Came {
    Runs,
    /// What it said at its end.
    Done(String),
    Wrong(String),
    /// The person stopped it, or said no.
    Stopped,
    /// It was not begun, and why. So many times in a row.
    LeftOut {
        why: String,
        times: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Every {
        minutes: u32,
    },
    /// At this minute of the day, where the computer is. Days from Monday, 0, to Sunday; none of them: every day.
    At {
        days: Vec<u8>,
        minute: u16,
        /// Later on the same days, one after the other. An older Nova knows only the first.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        also: Vec<u16>,
    },
    /// Checks failed on a pull request of the person.
    Red,
    /// Somebody asks the person for a review.
    Review,
    #[serde(untagged)]
    Unknown(Value),
}

/// What a person does with a routine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoRoutine {
    /// Makes one, or changes one. The sentence holds what and when, see `read`.
    Put {
        id: RoutineId,
        text: String,
        project: Option<WorkspaceId>,
        /// Nothing: it is called as before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Pause {
        id: RoutineId,
        paused: bool,
    },
    Limit {
        id: RoutineId,
        a_day: u32,
        minutes: u32,
    },
    /// Who does it from now on. Nothing: Nova takes the smallest one again.
    Model {
        id: RoutineId,
        pick: Option<Pick>,
    },
    /// Whether its runs read pages as the person.
    AsYou {
        id: RoutineId,
        on: bool,
    },
    /// Once now, beside its time.
    Now {
        id: RoutineId,
    },
    Drop {
        id: RoutineId,
    },
}

const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

impl When {
    /// These times on these days, each once.
    pub fn at(days: Vec<u8>, mut times: Vec<u16>) -> Option<Self> {
        times.sort_unstable();
        times.dedup();
        let also = times.split_off(1.min(times.len()));
        Some(Self::At { days, minute: times.pop()?, also })
    }

    /// The minutes of the day when it is due, the first one first.
    pub fn times(&self) -> Vec<u16> {
        if let Self::At { minute, also, .. } = self { [&[*minute], &also[..]].concat() } else { vec![] }
    }

    /// As everybody writes it, whatever their computer says: "every day at 8:00 and 17:00", "Mondays and Fridays at 9:30".
    pub fn words(&self) -> String {
        self.told(&clock)
    }

    /// The same with each time as `tells` writes it.
    pub fn told(&self, tells: &dyn Fn(u16) -> String) -> String {
        match self {
            Self::Every { minutes: 1 } => "every minute".into(),
            Self::Every { minutes: 60 } => "every hour".into(),
            Self::Every { minutes } if minutes.is_multiple_of(60) => format!("every {} hours", minutes / 60),
            Self::Every { minutes } => format!("every {minutes} minutes"),
            Self::At { days, .. } => {
                let at = listed(self.times().into_iter().map(tells).collect());
                match &days[..] {
                    [] => format!("every day at {at}"),
                    [0, 1, 2, 3, 4] => format!("weekdays at {at}"),
                    [5, 6] => format!("weekends at {at}"),
                    days => {
                        let name = |d: &u8| {
                            let day = DAYS[usize::from(*d) % 7];
                            format!("{}{}s", day[..1].to_uppercase(), &day[1..])
                        };
                        format!("{} at {at}", listed(days.iter().map(name).collect()))
                    }
                }
            }
            Self::Red => "when a check fails".into(),
            Self::Review => "when someone requests a review".into(),
            Self::Unknown(_) => "at a time this version of Nova doesn't support".into(),
        }
    }

    /// Only a time, with nothing beside it.
    pub fn read(text: &str) -> Option<Self> {
        let words = words_of(text);
        phrase(&words).filter(|(_, used)| *used == words.len()).map(|(when, _)| when)
    }
}

/// "8:00" or "17:30". Never a number alone, which nobody takes for a time.
pub fn clock(minute: u16) -> String {
    format!("{}:{:02}", minute / 60, minute % 60)
}

/// "one", "one and two", "one, two and three".
fn listed(mut all: Vec<String>) -> String {
    match (all.pop(), &all[..]) {
        (Some(last), [_, ..]) => format!("{} and {last}", all.join(", ")),
        (last, _) => last.unwrap_or_default(),
    }
}

/// What it is about, by the rule for all names. No name has an address: it ends before one, or goes on without it.
fn first_words(what: &str) -> Option<String> {
    let all: Vec<_> = what.split_whitespace().collect();
    let before = all.iter().position(|it| it.contains('@')).filter(|at| *at > 1).unwrap_or(all.len());
    first_name(&all[..before].iter().filter(|it| !it.contains('@')).copied().collect::<Vec<_>>().join(" "), &[])
}

impl Routine {
    /// Its name, or the first words of what it does.
    pub fn called(&self) -> String {
        let own = Some(&self.name).filter(|it| !it.is_empty()).cloned();
        own.or_else(|| first_words(&self.what)).unwrap_or_else(|| "Routine".into())
    }

    /// Whether this sentence makes the same one, however it writes the time.
    pub fn is(&self, sentence: &str) -> bool {
        read(sentence).is_some_and(|(when, what)| when == self.when && what.to_lowercase() == self.what.to_lowercase())
    }

    /// It does what this sentence says, at that time or at others too.
    pub fn covers(&self, sentence: &str) -> bool {
        let Some((when, what)) = read(sentence) else { return false };
        let also = match (&when, &self.when) {
            (When::At { days, .. }, When::At { days: mine, .. }) => {
                days == mine && when.times().iter().all(|it| self.when.times().contains(it))
            }
            _ => when == self.when,
        };
        also && what.to_lowercase() == self.what.to_lowercase()
    }

    /// Both do the same on the same days, each at its own time.
    pub fn twin(&self, other: &Self) -> bool {
        let days = |it: &Self| if let When::At { days, .. } = &it.when { Some(days.clone()) } else { None };
        self.id != other.id
            && (&self.what, self.project, &self.paused) == (&other.what, other.project, &other.paused)
            && days(self).is_some_and(|it| Some(it) == days(other))
    }

    /// The sentence that makes it again.
    pub fn sentence(&self) -> String {
        let when = self.when.words();
        let mut letters = when.chars();
        let first = letters.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
        format!("{first}{}: {}", letters.as_str(), self.what)
    }
}

/// The time at the beginning or the end of a sentence, and what is left of it: "Every day at 8 tell me what changed".
pub fn read(sentence: &str) -> Option<(When, String)> {
    let words = words_of(sentence);
    let tidy = |from: usize, to: usize| {
        let what = sentence.get(from..to)?.trim_matches(|c: char| c.is_whitespace() || ",:;".contains(c));
        let mut letters = what.chars();
        let first = letters.next()?.to_uppercase().collect::<String>();
        Some(first + letters.as_str())
    };
    if let Some((when, used)) = phrase(&words) {
        // Past the end when that was all of it.
        return Some((when, tidy(words.get(used)?.at, sentence.len())?));
    }
    (1..words.len()).find_map(|from| {
        let (when, used) = phrase(&words[from..])?;
        (from + used == words.len()).then(|| Some((when, tidy(0, words[from].at)?)))?
    })
}

/// The same with a name before it: "Gmail check, every day at 9:00 and 17:00: look at my mail".
pub fn read_named(sentence: &str) -> Option<(Option<String>, When, String)> {
    let named = sentence.split_once(", ").and_then(|(name, rest)| {
        let (when, what) = rest.split_once(": ")?;
        let what = begins_large(what.trim());
        Some((Some(name.trim().to_owned()), When::read(when)?, what)).filter(|it| !it.2.is_empty())
    });
    named.or_else(|| read(sentence).map(|(when, what)| (None, when, what)))
}

/// A word in small letters, without the signs around it, and where it begins.
struct Word {
    at: usize,
    is: String,
    /// A comma stands behind it, or a colon, where the time is over.
    comma: bool,
    colon: bool,
}

fn words_of(text: &str) -> Vec<Word> {
    let mut all = vec![];
    let mut at = 0;
    for piece in text.split_inclusive(char::is_whitespace) {
        let is = piece.trim_matches(|c: char| c.is_whitespace() || ".,:;!?\"'()".contains(c)).to_lowercase();
        if !is.is_empty() {
            let ends = |c: char| piece.trim_end().ends_with(c);
            all.push(Word { at, is, comma: ends(','), colon: ends(':') });
        }
        at += piece.len();
    }
    all
}

/// The longest time that these words begin with, and how many of them it takes.
fn phrase(words: &[Word]) -> Option<(When, usize)> {
    let is = |at: usize| words.get(at).map_or("", |w| &*w.is);
    let all = |from: usize, what: &str| {
        let count = what.split(' ').count();
        what.split(' ').enumerate().all(|(i, word)| is(from + i) == word).then_some(count)
    };
    if is(0) == "when" || is(0) == "whenever" {
        let red =
            ["a check goes red", "a check fails", "a check failed", "checks fail", "checks go red", "the checks fail"];
        let review = [
            "somebody asks for a review",
            "somebody asks me for a review",
            "someone asks for a review",
            "someone asks me for a review",
            "someone requests a review",
            "somebody requests a review",
            "a review is asked of me",
        ];
        let fits = |these: &[&str]| these.iter().filter_map(|it| all(1, it)).max();
        return fits(&red).map(|n| (When::Red, n + 1)).or_else(|| fits(&review).map(|n| (When::Review, n + 1)));
    }
    if is(0) == "hourly" {
        return Some((When::Every { minutes: 60 }, 1));
    }
    if is(0) == "every" {
        let (count, unit) = is(1).parse::<u32>().map_or((1, 1), |n| (n, 2));
        let minutes = match is(unit) {
            "minute" | "minutes" | "min" | "mins" => Some(count),
            "hour" | "hours" => count.checked_mul(60),
            _ => None,
        };
        if let Some(minutes) = minutes {
            // More than a week apart is a day of the month, and there is no word for that yet.
            return (1..=7 * 24 * 60).contains(&minutes).then_some((When::Every { minutes }, unit + 1));
        }
    }
    // "at 8 every day" as well as "every day at 8".
    let (first, from) = time(words).map_or((None, 0), |(times, used)| (Some(times), used));
    let (days, usual, used) = days(&words[from..])?;
    let to = from + used;
    let (times, end) = match first {
        Some(times) => (times, to),
        None => time(&words[to..]).map_or((vec![usual], to), |(times, used)| (times, to + used)),
    };
    Some((When::at(days, times)?, end))
}

/// Which days, at what time of theirs when nobody says one, and how many words that took.
fn days(words: &[Word]) -> Option<(Vec<u8>, u16, usize)> {
    let is = |at: usize| words.get(at).map_or("", |w| &*w.is);
    let from = usize::from(matches!(is(0), "every" | "each" | "on"));
    let every = from == 1 && is(0) != "on";
    let one = |word: &str| {
        let day = DAYS.iter().position(|d| *d == word.strip_suffix('s').unwrap_or(word))?;
        // "Monday" alone is one day and not each of them.
        (every || word.ends_with('s')).then_some(day as u8)
    };
    match is(from) {
        "daily" => return Some((vec![], 8 * 60, from + 1)),
        "day" if every => return Some((vec![], 8 * 60, 2)),
        "morning" if every => return Some((vec![], 8 * 60, 2)),
        "evening" if every => return Some((vec![], 18 * 60, 2)),
        "night" if every => return Some((vec![], 22 * 60, 2)),
        "weekdays" => return Some((vec![0, 1, 2, 3, 4], 8 * 60, from + 1)),
        "weekday" if every => return Some((vec![0, 1, 2, 3, 4], 8 * 60, 2)),
        "weekends" => return Some((vec![5, 6], 8 * 60, from + 1)),
        "weekend" if every => return Some((vec![5, 6], 8 * 60, 2)),
        _ => {}
    }
    let mut all = vec![one(is(from))?];
    let mut at = from + 1;
    loop {
        let next = at + usize::from(is(at) == "and");
        let Some(day) = one(is(next)) else { break };
        all.push(day);
        at = next + 1;
    }
    all.sort_unstable();
    all.dedup();
    Some((if all.len() == 7 { vec![] } else { all }, 8 * 60, at))
}

/// "at 8", "at 8:30, 12:00 and 5 pm", "at 9 and at noon": the minutes of the day, and how many words that took.
fn time(words: &[Word]) -> Option<(Vec<u16>, usize)> {
    let is = |at: usize| words.get(at).map_or("", |w| &*w.is);
    if is(0) != "at" {
        return None;
    }
    let (first, used, _) = moment(&words[1..])?;
    let (mut all, mut at) = (vec![first], 1 + used);
    let mut sure = (1, at);
    loop {
        let and = usize::from(is(at) == "and");
        let again = usize::from(is(at + and) == "at");
        if words[at - 1].colon || and == 0 && !words[at - 1].comma {
            break;
        }
        let Some((one, used, clear)) = words.get(at + and + again..).and_then(moment) else { break };
        all.push(one);
        at += and + again + used;
        // "At 8, 3 things that matter" has one time. A number after a comma counts once an "and" follows it.
        if and + again > 0 || clear {
            sure = (all.len(), at);
        }
    }
    all.truncate(sure.0);
    Some((all, sure.1))
}

/// "8", "8:30", "5 pm", "noon": the minute of the day, how many words that took, and whether it can be nothing else.
fn moment(words: &[Word]) -> Option<(u16, usize, bool)> {
    let is = |at: usize| words.get(at).map_or("", |w| &*w.is);
    match is(0) {
        "noon" => return Some((12 * 60, 1, true)),
        "midnight" => return Some((0, 1, true)),
        _ => {}
    }
    let (number, glued) = match is(0) {
        it if it.ends_with("am") || it.ends_with("pm") => it.split_at(it.len() - 2),
        it => (it, ""),
    };
    let (h, m) = number.split_once([':', '.']).unwrap_or((number, "0"));
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    let (half, used) = match (glued, is(1)) {
        ("", "am" | "pm") => (is(1), 2),
        ("", "a.m" | "p.m") => (if is(1) == "a.m" { "am" } else { "pm" }, 2),
        ("", "o'clock") => ("", 2),
        (glued, _) => (glued, 1),
    };
    let clear = used == 2 || !half.is_empty() || number.contains(':');
    let h = match half {
        "" if h < 24 => h,
        "am" if (1..=12).contains(&h) => h % 12,
        "pm" if (1..=12).contains(&h) => h % 12 + 12,
        _ => return None,
    };
    (m < 60).then_some((h * 60 + m, used, clear))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn at(days: &[u8], minute: u16) -> When {
        When::at(days.into(), vec![minute]).unwrap()
    }

    fn twice(days: &[u8], times: &[u16]) -> When {
        When::at(days.into(), times.into()).unwrap()
    }

    #[test]
    fn a_sentence_is_a_time_and_what_to_do() {
        for (said, when, what) in [
            ("Every day at 8 tell me what changed in the shop.", at(&[], 480), "Tell me what changed in the shop."),
            ("tell me what changed, every day at 8.", at(&[], 480), "Tell me what changed"),
            ("At 17:30 every weekday, sum up the day", at(&[0, 1, 2, 3, 4], 1050), "Sum up the day"),
            ("Mondays look at the plan", at(&[0], 480), "Look at the plan"),
            ("On Mondays and Fridays at 9:30 look at the plan", at(&[0, 4], 570), "Look at the plan"),
            ("every sunday, monday and tuesday at 5 pm rest", at(&[0, 1, 6], 1020), "Rest"),
            ("Every evening read the news", at(&[], 1080), "Read the news"),
            ("Every day at 9 and 17 check my mail", twice(&[], &[540, 1020]), "Check my mail"),
            ("Check my mail every day at 9 AM and 5 PM.", twice(&[], &[540, 1020]), "Check my mail"),
            ("Mondays at 17:00, 9:30 and at noon: look", twice(&[0], &[570, 720, 1020]), "Look"),
            ("At 8, 12 and 18 every day look", twice(&[], &[480, 720, 1080]), "Look"),
            ("Every day at 8: and 5 more", at(&[], 480), "And 5 more"),
            ("Every day at 8, 3 things that matter", at(&[], 480), "3 things that matter"),
            ("Every minute say hello", When::Every { minutes: 1 }, "Say hello"),
            ("every 2 hours: look", When::Every { minutes: 120 }, "Look"),
            ("When a check fails, find out why", When::Red, "Find out why"),
            ("Tell me when somebody asks me for a review", When::Review, "Tell me"),
        ] {
            assert_eq!(read(said), Some((when, what.to_owned())), "{said}");
        }
    }

    #[test]
    fn a_name_can_stand_before_the_time() {
        let read = |said: &str| read_named(said).unwrap();
        let look = |name: Option<&str>, when| (name.map(Into::into), when, "Look at my mail".to_owned());
        let twice = twice(&[], &[540, 1020]);
        assert_eq!(
            read("Gmail check, every day at 9:00 and 17:00: look at my mail"),
            look(Some("Gmail check"), twice.clone())
        );
        assert_eq!(read("Every day at 9, 13:00 and 17: look at my mail").0, None);
        assert_eq!(read("Look at my mail, every day at 9 and 17"), look(None, twice));
    }

    #[test]
    fn what_has_no_time_that_repeats_is_no_routine() {
        for said in [
            "Tell me what changed",
            "Every day at 8",
            "Look at it on Monday",
            "Every day at 25 look",
            "",
            "Every 0 minutes look",
            "every person at the table",
            "Send it at 8",
            "When it rains take an umbrella",
        ] {
            let read = read(said);
            // An odd time is no part of the time. Then it says so in what is left, where the person sees it.
            assert!(read.is_none() || said.contains("25"), "{said}: {read:?}");
        }
    }

    #[test]
    fn the_words_of_a_time_mean_the_same_time_again() {
        for when in [
            at(&[], 480),
            at(&[0], 570),
            at(&[0, 4, 6], 0),
            at(&[5, 6], 1439),
            at(&[0, 1, 2, 3, 4], 60),
            twice(&[], &[540, 1020]),
            twice(&[0, 4], &[0, 570, 1439]),
            When::Every { minutes: 1 },
            When::Every { minutes: 15 },
            When::Every { minutes: 60 },
            When::Every { minutes: 180 },
            When::Red,
            When::Review,
        ] {
            assert_eq!(When::read(&when.words()), Some(when.clone()), "{}", when.words());
        }
        // The window sends the sentence back, maybe to an engine of 0.0.13, and that one knows these alone.
        let older = ["when somebody asks for a review", "when someone asks for a review"];
        assert!(older.contains(&&*When::Review.words()), "{}", When::Review.words());
        assert_eq!(at(&[0, 4], 570).words(), "Mondays and Fridays at 9:30");
        assert_eq!(twice(&[], &[1020, 540]).words(), "every day at 9:00 and 17:00");
        let half = |it: u16| format!("{} {}", it / 60 % 12, if it < 720 { "AM" } else { "PM" });
        assert_eq!(twice(&[], &[540, 1020]).told(&half), "every day at 9 AM and 5 PM");
    }

    /// What was stored before has neither a name nor a second time, and an older Nova reads the first one of several.
    #[test]
    fn an_older_routine_is_read_and_a_new_one_is_shown_by_an_older_nova() {
        let old = r#"{"at": {"days": [0], "minute": 540}}"#;
        assert_eq!(serde_json::from_str::<When>(old).unwrap(), at(&[0], 540));
        assert_eq!(serde_json::to_value(at(&[0], 540)).unwrap(), serde_json::from_str::<Value>(old).unwrap());
        let new = serde_json::to_value(twice(&[0], &[540, 1020])).unwrap();
        assert_eq!(new, serde_json::json!({"at": {"days": [0], "minute": 540, "also": [1020]}}));
        let put = r#"{"put": {"id": "00000000-0000-0000-0000-000000000000", "text": "Every day at 8 look", "project": null}}"#;
        assert!(matches!(serde_json::from_str(put).unwrap(), DoRoutine::Put { name: None, .. }));
        // One of 0.0.11 says nothing of pages, so it opens none.
        let was =
            serde_json::to_string(&Routine::new(RoutineId::new(), "Look".into(), When::Every { minutes: 60 }, None, 0));
        let was = was.unwrap();
        assert!(!was.contains("as_you") && !serde_json::from_str::<Routine>(&was).unwrap().as_you, "{was}");
    }

    #[test]
    fn a_routine_has_a_short_name_given_or_from_its_first_words() {
        let called =
            |what: &str| Routine::new(RoutineId(uuid::Uuid::nil()), what.into(), at(&[], 480), None, 0).called();
        for (what, name) in [
            (
                "Quick check of Someone's Gmail (someone@example.com) via the signed-in browser",
                "Quick check of Someone's Gmail",
            ),
            (
                "Check someone@example.com read-only via Nova Gmail. Review incoming mail.",
                "Check read-only via Nova Gmail",
            ),
            ("tell me what changed in the shop", "What changed in the shop"),
            ("Look: then say it", "Look then say it"),
            ("someone@example.com", "Routine"),
        ] {
            assert_eq!(called(what), name, "{what}");
        }
        let mut it = Routine::new(RoutineId(uuid::Uuid::nil()), "Say hello".into(), at(&[], 540), None, 0);
        assert!(
            it.is("Every day at 9: Say hello")
                && it.is("every day at 9:00 say hello")
                && !it.is("Every day at 8: Say hello")
        );
        let more = Routine { when: twice(&[], &[540, 1020]), ..it.clone() };
        assert!(
            more.covers("Every day at 17: Say hello")
                && !more.covers("Every day at 18: Say hello")
                && !more.is("Every day at 17: Say hello")
        );
        it.name = "Morning".into();
        assert_eq!(it.called(), "Morning");
        let other = |when| Routine { id: RoutineId(uuid::Uuid::max()), when, ..it.clone() };
        assert!(it.twin(&other(at(&[], 1020))) && !it.twin(&other(at(&[0], 1020))) && !it.twin(&it));
    }
}
