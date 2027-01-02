//! The Inbox as a table: one line for each thing, whatever it came from. Here is what stands in its columns, how it is
//! sorted and what goes together. What needs the person says it with the words of its `Notice`.

use crate::{
    Desk, Need, Sign,
    notice::{About, Notice, Tells},
    usage, words,
};
use nova_model::{
    ASKS_REVIEW, HostId, Ms,
    brain::{Kind, Stand, Talk, past_greeting},
};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, cmp::Ordering};

const DAY: Ms = 24 * 3_600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    From,
    About,
    Source,
    State,
    #[default]
    When,
}

pub const COLUMNS: [(Column, &str); 5] = [
    (Column::From, "From"),
    (Column::About, "Subject"),
    (Column::Source, "Source"),
    (Column::State, "Status"),
    (Column::When, "When"),
];

/// Those that stand in the table. The sign of a line says where it is from, and a dot how it stands.
pub const HEADS: [(Column, &str); 3] = [COLUMNS[0], COLUMNS[1], COLUMNS[4]];

/// A press on a head sorts by it, and a second one turns it round. Without `turned` a name begins with A, and a time with now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Sorts {
    pub by: Column,
    #[serde(default)]
    pub turned: bool,
}

impl Sorts {
    pub fn press(&mut self, by: Column) {
        *self = Self { by, turned: self.by == by && !self.turned };
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Together {
    #[default]
    Day,
    Source,
    Person,
    State,
}

pub const TOGETHER: [(Together, &str); 4] =
    [(Together::Day, "day"), (Together::Source, "source"), (Together::Person, "person"), (Together::State, "state")];

/// Since when, by the days at the wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Span {
    Today,
    Week,
    Month,
}

pub const SPANS: [(Span, &str, Ms); 3] =
    [(Span::Today, "Today", 0), (Span::Week, "Last 7 days", 6), (Span::Month, "Last 30 days", 29)];

/// What the person lets through. It stays as it is until they change it, and stands over the list as long.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Sifted {
    pub who: Vec<String>,
    /// Sources, by their keys here.
    pub feeds: Vec<String>,
    pub since: Option<Span>,
    pub unread: bool,
    /// Only what came to this computer.
    pub on: Option<HostId>,
    pub not_who: Vec<String>,
    pub not_feeds: Vec<String>,
}

impl Sifted {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// One more, or it is taken away again.
    pub fn turn(all: &mut Vec<String>, it: &str) {
        match all.iter().position(|one| one == it) {
            Some(n) => _ = all.remove(n),
            None => all.push(it.to_owned()),
        }
    }
}

/// In which order the things in the Library stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MadeBy {
    Name,
    Type,
    /// Also what an older window makes of one that it does not know.
    #[default]
    #[serde(other)]
    Newest,
}

/// What belongs together in the Library and is one stack there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MadeIn {
    Project,
    Kind,
    /// Each stands alone.
    None,
    /// Also what an older window makes of one that it does not know.
    #[default]
    #[serde(other)]
    Session,
}

/// As what one sees that which Nova knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryAs {
    Words,
    /// How often sessions were given it.
    Use,
    /// Also what an older window makes of one that it does not know.
    #[default]
    #[serde(other)]
    Picture,
}

/// How the person made it. Nothing is as wide as it comes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    pub sorts: Sorts,
    pub together: Together,
    pub sift: Sifted,
    pub from: Option<u16>,
    /// What one reads beside it.
    pub reads: Option<u16>,
    /// The person read once what Clear does to a letter in its mailbox.
    pub knows_clear: bool,
}

impl Table {
    /// The newest first, by their days: the only order in which those that one sees are enough.
    pub fn is_by_time(&self) -> bool {
        self.sorts == Sorts::default() && self.together == Together::Day
    }
}

/// What is wanted, or how it stands. In the order in which they are sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    Asks,
    Question,
    Review,
    Failed,
    Limit,
    /// It needs the person, and nothing says surely what for.
    Waits,
    /// The person wrote it, and it never went.
    Draft,
    Works,
    /// The person gave it to a session, which works on it, wants to know something, or has ended.
    WithAgent,
    AgentAsks,
    AgentDone,
    New,
    Read,
    Later,
    Done,
}

impl State {
    pub fn says(self) -> &'static str {
        match self {
            Self::Asks => "Asks to run",
            Self::Question => "Question",
            Self::Review => "Review",
            Self::Failed => "Failed",
            Self::Limit => "Limit reached",
            Self::Waits => "Waiting",
            Self::Draft => "Draft",
            Self::Works => "Working",
            Self::WithAgent => "With agent",
            Self::AgentAsks => "Agent has a question",
            Self::AgentDone => "Agent finished",
            Self::New => "New",
            Self::Read => "Read",
            Self::Later => "Later",
            Self::Done => words::DONE,
        }
    }
}

/// What stands in one line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line<'a, T> {
    pub is: T,
    pub who: Cow<'a, str>,
    pub title: Cow<'a, str>,
    pub about: Cow<'a, str>,
    pub source: Cow<'a, str>,
    pub state: State,
    /// When it came, and in Later when it comes back.
    pub at: Ms,
    /// It stands over all others.
    pub needs: bool,
    pub unseen: bool,
}

/// The heads of what goes together, in their order.
#[derive(Clone, Debug, PartialEq)]
pub struct Part<'a, T> {
    pub name: Cow<'a, str>,
    pub lines: Vec<Line<'a, T>>,
}

pub const NEEDS: &str = "Needs you";

/// Letters and digits as one reads them. Two names that differ only in how large they are written stand together.
pub fn reads(a: &str, b: &str) -> Ordering {
    let low = |it: &'_ str| it.chars().flat_map(char::to_lowercase).collect::<String>();
    // Most differ in their first letter, and nothing has to be made for that.
    match (a.bytes().next(), b.bytes().next()) {
        (Some(x), Some(y)) if x.is_ascii() && y.is_ascii() && !x.eq_ignore_ascii_case(&y) => {
            x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase())
        }
        _ => low(a).cmp(&low(b)),
    }
}

/// The number of the day that it is at the wall.
pub fn day_of(at: Ms, ahead: Ms) -> Ms {
    (at + ahead).div_euclid(DAY)
}

/// Which of these it was: these are all there are.
pub const DAYS: [&str; 4] = ["Today", "Yesterday", "This week", "Earlier"];

pub fn day(at: Ms, now: Ms, ahead: Ms) -> &'static str {
    match day_of(now, ahead) - day_of(at, ahead) {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=6 => "This week",
        _ => "Earlier",
    }
}

/// On which day it comes back.
fn day_of_return(at: Ms, now: Ms, ahead: Ms) -> Cow<'static, str> {
    let day = day_of(at, ahead);
    match day - day_of(now, ahead) {
        ..=0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 => usage::weekday(day).into(),
        _ => usage::dated(day, day_of(now, ahead)).into(),
    }
}

/// Sorted, and in its parts. What needs the person is always the first. `ahead`: how far the clock at the wall is.
pub fn parts<'a, T>(mut all: Vec<Line<'a, T>>, sorts: Sorts, by: Together, now: Ms, ahead: Ms) -> Vec<Part<'a, T>> {
    let order = |a: &Line<T>, b: &Line<T>| {
        let is = match sorts.by {
            Column::From => reads(&a.who, &b.who),
            Column::About => reads(&a.title, &b.title),
            Column::Source => reads(&a.source, &b.source),
            Column::State => a.state.cmp(&b.state),
            // What comes back first is first.
            Column::When if a.state == State::Later && b.state == State::Later => a.at.cmp(&b.at),
            Column::When => b.at.cmp(&a.at),
        };
        let is = if sorts.turned { is.reverse() } else { is };
        // Among the same the newest is first, whichever way they are turned.
        is.then_with(|| b.at.cmp(&a.at))
    };
    let mut parts: Vec<Part<T>> = vec![];
    let mut places = std::collections::HashMap::<String, usize>::new();
    all.sort_by(|a, b| b.needs.cmp(&a.needs).then_with(|| order(a, b)));
    for line in all {
        let name: Cow<str> = match by {
            _ if line.needs => NEEDS.into(),
            Together::Day if line.state == State::Later => day_of_return(line.at, now, ahead),
            Together::Day => day(line.at, now, ahead).into(),
            Together::Source => line.source.clone(),
            Together::Person => line.who.clone(),
            Together::State => line.state.says().into(),
        };
        let at = *places.entry(name.to_lowercase()).or_insert_with(|| {
            parts.push(Part { name, lines: vec![] });
            parts.len() - 1
        });
        parts[at].lines.push(line);
    }
    // Days follow each other whatever the lines are sorted by. Of the others the one with the first line is first, or by
    // name when that says nothing of them.
    let rank = |part: &Part<T>| match by {
        _ if part.lines[0].needs => 0,
        Together::Day => ["Today", "Yesterday", "This week"].iter().position(|it| *it == part.name).unwrap_or(3) + 1,
        Together::State => part.lines[0].state as usize + 1,
        _ => 1,
    };
    parts.sort_by_key(rank);
    if by == Together::Day && sorts.by == Column::When && sorts.turned {
        let first = parts.iter().take_while(|it| it.lines[0].needs).count();
        parts[first..].reverse();
    }
    parts
}

impl Desk {
    /// What needs the person, in the words that it has everywhere.
    pub fn line_of<T>(&self, is: T, it: &Notice) -> Line<'static, T> {
        Line {
            is,
            who: it.who.clone().into(),
            title: it.what.clone().into(),
            about: it.more.clone().into(),
            source: it.place.clone().into(),
            state: self.wanted(it),
            at: it.at,
            needs: true,
            unseen: true,
        }
    }

    fn wanted(&self, it: &Notice) -> State {
        let decision = if let About::Need(Need::Decision(id)) = it.of { self.decision(id) } else { None };
        match it.tells {
            _ if matches!(it.of, About::Need(Need::Typed(_))) => State::Draft,
            Tells::Asks => State::Asks,
            Tells::Failed => State::Failed,
            Tells::Limit => State::Limit,
            Tells::Done => State::Done,
            Tells::Question if matches!(it.of, About::Need(Need::Asks(_) | Need::Errand(_))) => State::Question,
            _ if decision.is_some_and(|it| it.source == "github" && it.why.contains(ASKS_REVIEW)) => State::Review,
            // They ask, and one reads it.
            _ if it.what.contains('?') || it.more.contains('?') => State::Question,
            _ => State::Waits,
        }
    }

    /// Something that came in. `feed`: what its place is called.
    pub fn line_of_talk<'a, T>(&self, is: T, it: &'a Talk, feed: &'a str) -> Line<'a, T> {
        let (title, about) = beside(it);
        let met = it.met.as_deref();
        let long = met.and_then(words::took_a_meeting);
        let session = it.thing.filter(|_| it.kind == Kind::Agent).and_then(|id| self.entry(id));
        let works = session.as_ref().is_some_and(|it| matches!(it.sign, Sign::Works(_)));
        Line {
            is,
            who: match it.hit_mine {
                Some(true) => "You".into(),
                Some(false) => it.hit_who.as_deref().filter(|name| !name.is_empty()).unwrap_or(feed).into(),
                None if let Some(who) = met.and_then(|it| words::met_short(&it.who)) => who.into(),
                None if it.who.is_empty() || met.is_some() => feed.into(),
                None => it.who.as_str().into(),
            },
            title: title.into(),
            about: long.map_or(about.into(), |long| format!("{long}. {about}").trim_end().to_owned().into()),
            source: feed.into(),
            state: match it.stand {
                Stand::Done => State::Done,
                Stand::Later => State::Later,
                _ if works => State::Works,
                Stand::New => State::New,
                Stand::Seen => State::Read,
            },
            at: it.until.filter(|_| it.stand == Stand::Later).unwrap_or(it.at),
            needs: false,
            unseen: it.stand == Stand::New,
        }
    }
}

/// What somebody asks, or else what it is about, and one more thing: its subject or its first words. Who wrote stands beside
/// them, and a talk with one person is called like them.
pub(crate) fn beside(it: &Talk) -> (&str, &str) {
    let named = it.kind == Kind::Message && it.title == it.who || it.title.trim().is_empty();
    let line = past_greeting(&it.line);
    match (named, &*it.asks) {
        (true, "") => (line, ""),
        (true, asks) => {
            let begins = line.get(..asks.len()).is_some_and(|it| it.eq_ignore_ascii_case(asks));
            (asks, if begins { line[asks.len()..].trim_start() } else { line })
        }
        // The subject asks it already.
        (false, asks) if asks.is_empty() || it.title.contains('?') => (&it.title, line),
        (false, asks) => (asks, &it.title),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(who: &'static str, source: &'static str, state: State, at: Ms) -> Line<'static, u32> {
        let needs = state < State::Works;
        Line {
            is: 0,
            who: who.into(),
            title: who.into(),
            about: "".into(),
            source: source.into(),
            state,
            at,
            needs,
            unseen: false,
        }
    }

    fn reads_as(all: &[Part<u32>]) -> Vec<String> {
        all.iter()
            .map(|it| format!("{}: {}", it.name, it.lines.iter().map(|it| &*it.who).collect::<Vec<_>>().join(" ")))
            .collect()
    }

    #[test]
    fn a_line_says_what_is_asked_and_never_hello() {
        let says = |kind, title: &str, line: &str, asks: &str| {
            let (who, title, line, asks) = ("Cleo".into(), title.into(), line.into(), asks.into());
            let it = Talk { kind, who, title, line, asks, ..Talk::default() };
            let (a, b) = beside(&it);
            (a.to_owned(), b.to_owned())
        };
        let is = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let (mail, talk) = (Kind::Mail, Kind::Message);
        assert_eq!(says(mail, "Thursday", "Hello Ada, is ten fine?", "Is ten fine?"), is("Is ten fine?", "Thursday"));
        assert_eq!(says(mail, "Is ten fine?", "Hi Ada, she waits.", "Or later?"), is("Is ten fine?", "she waits."));
        assert_eq!(says(mail, "Thursday", "Hello Ada, it is ten.", ""), is("Thursday", "it is ten."));
        assert_eq!(says(talk, "Cleo", "Hey Ada, is ten fine?", "Is ten fine?"), is("Is ten fine?", ""));
        assert_eq!(says(talk, "Cleo", "Is ten fine? I wait.", "Is ten fine?"), is("Is ten fine?", "I wait."));
        assert_eq!(says(mail, "", "Hello Ada, it is ten.", ""), is("it is ten.", ""));
    }

    const NOW: Ms = 100 * DAY + 12 * 3_600_000;

    fn some() -> Vec<Line<'static, u32>> {
        vec![
            line("cleo", "Linear", State::New, NOW - 60_000),
            line("Bo", "Messages", State::Question, NOW - 2 * DAY),
            line("Ada", "Linear", State::Read, NOW - DAY),
            line("bank", "Mail", State::Read, NOW - 40 * DAY),
            line("Iris", "Mail", State::New, NOW - 30_000),
        ]
    }

    #[test]
    fn what_needs_one_is_first_however_it_is_sorted_and_a_second_press_turns_it_round() {
        let mut sorts = Sorts::default();
        let is = |sorts, by| reads_as(&parts(some(), sorts, by, NOW, 0));
        assert_eq!(is(sorts, Together::Day), ["Needs you: Bo", "Today: Iris cleo", "Yesterday: Ada", "Earlier: bank"]);
        sorts.press(Column::When);
        assert_eq!(is(sorts, Together::Day), ["Needs you: Bo", "Earlier: bank", "Yesterday: Ada", "Today: cleo Iris"]);
        sorts.press(Column::From);
        assert!(!sorts.turned, "another column begins as it is read");
        assert_eq!(is(sorts, Together::Day), ["Needs you: Bo", "Today: cleo Iris", "Yesterday: Ada", "Earlier: bank"]);
        assert_eq!(is(sorts, Together::Source), ["Needs you: Bo", "Linear: Ada cleo", "Mail: bank Iris"]);
        sorts.press(Column::From);
        assert_eq!(is(sorts, Together::Source), ["Needs you: Bo", "Mail: Iris bank", "Linear: cleo Ada"]);
        assert_eq!(is(Sorts::default(), Together::State), ["Needs you: Bo", "New: Iris cleo", "Read: Ada bank"]);
    }

    /// The day is that of the wall where the person is.
    #[test]
    fn a_day_begins_at_midnight_where_one_is() {
        let hour = 3_600_000;
        let late = 100 * DAY + hour;
        assert_eq!((day(late - 2 * hour, late, 0), day(late - 2 * hour, late, 5 * hour)), ("Yesterday", "Today"));
    }

    #[test]
    fn ten_thousand_are_sorted_within_a_picture() {
        let names: Vec<String> =
            (0..10_000).map(|n| format!("{} {n}", ["Ada", "bo", "Cleo", "iris"][n * 7 % 4])).collect();
        let all = |by| {
            let lines = names.iter().enumerate().map(|(n, who)| Line {
                who: (&**who).into(),
                title: (&**who).into(),
                ..line("", "Mail", State::Read, NOW - n as Ms * 60_000)
            });
            let lines: Vec<_> = lines.collect();
            let since = std::time::Instant::now();
            let parts = parts(lines, Sorts { by, turned: false }, Together::Day, NOW, 0);
            (parts.iter().map(|it| it.lines.len()).sum::<usize>(), since.elapsed())
        };
        for by in COLUMNS.map(|it| it.0) {
            let (many, took) = all(by);
            println!("{by:?}: {took:?}");
            assert_eq!(many, 10_000);
        }
    }
}
