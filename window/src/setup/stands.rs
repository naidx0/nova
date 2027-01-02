//! How Nova itself stands: the newest, one on its way, one that waits. One place says it for the line at the bottom and
//! for the settings, so the two never tell a person different things. The line at the bottom has only what somebody can
//! do something about, or has to know. Nothing here knows any kit.

use nova_model::Ms;
use nova_setup::Version;

use super::Said;
use super::engine::Runs;
use super::place::{Line, Look};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// This copy has no place that new ones could come to.
    Copy,
    Off,
    /// The newest, or newer than what the list offers. The moment of the last look, when there was one.
    Newest(Option<Ms>),
    Looks,
    Comes(Version, u8),
    Ready(Version),
    /// This window is new already, and the engine of before works on.
    Waits {
        version: Version,
        on: String,
        /// It is only one that it waits for.
        one: bool,
        whom: String,
        said: bool,
    },
    /// The first window of this version.
    New(Version),
    Away,
    /// Nothing was taken, and why. `long`: so it has been for a day.
    Refused {
        why: String,
        long: bool,
    },
    Full(String),
    /// One came and showed no window. `said`: somebody read that, or opened Nova again since.
    Back {
        bad: Version,
        now: Version,
        said: bool,
    },
    /// The first is news for the line at the bottom, whatever else goes on. The settings say the second meanwhile.
    Over(Box<State>, Box<State>),
}

/// What one press does. A state in which nothing can be done has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Update,
    Finish,
    Check,
    News,
    Tell,
    /// It was read, and goes from the line at the bottom.
    Seen,
    /// Opens the page with the newest, for a copy that nothing comes to.
    Get,
}

impl Does {
    pub fn word(self) -> &'static str {
        match self {
            Self::Update => "Update",
            Self::Finish => "Update now",
            Self::Check => "Check",
            Self::News => "What's new",
            Self::Tell => "Report a problem",
            Self::Seen => "OK",
            Self::Get => "Download",
        }
    }
}

/// In smaller letters.
#[derive(Clone, Debug, PartialEq)]
pub enum Small {
    Under(&'static str),
    /// How long ago that was, which goes on by itself.
    Ago(Ms),
    /// It is at work: the sign turns.
    Turns,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Say {
    pub words: String,
    pub small: Option<Small>,
    /// The whole of it, under the pointer.
    pub tip: Option<String>,
    pub does: Option<Does>,
}

fn say(words: impl Into<String>, does: impl Into<Option<Does>>) -> Say {
    Say { words: words.into(), does: does.into(), ..Say::default() }
}

/// Nothing is known that the line at the bottom could say.
pub fn quiet(said: &Said) -> bool {
    let read = said.back.is_none_or(|(_, read)| read);
    matches!(said.line, Line::Nothing) && said.engine.is_none() && said.new.is_none() && read
}

/// Everything that is known, as the one thing that counts most. `mine`: this version. `looks`: whether new ones come by
/// themselves, and nothing where none can. `sessions`: the names of those that work. What lies ready can be taken also while
/// a look goes on or a still newer one comes: its button does not go away each hour. It is also the answer to
/// one that did not open. Over all else the line at the bottom has what is new.
pub fn state(said: &Said, looks: Option<bool>, mine: Version, sessions: Vec<String>) -> State {
    if let Line::Ready(version) = said.line {
        return State::Ready(version);
    }
    let waits = said.engine.as_ref().map(|runs| {
        let ((on, one), whom) = (on(runs), runs.words(sessions));
        State::Waits { version: mine, on, one, whom, said: said.told }
    });
    let under = waits.unwrap_or_else(|| match (looks, &said.line, said.look) {
        (None, ..) => State::Copy,
        (Some(false), ..) => State::Off,
        (_, _, Look::Looks) => State::Looks,
        (_, _, Look::Comes(version, part)) => State::Comes(version, part),
        (_, Line::Full(why), _) => State::Full(why.clone()),
        (_, Line::Refused { why, long }, _) => State::Refused { why: why.clone(), long: *long },
        (_, _, Look::Away) => State::Away,
        (_, _, look) => match said.back {
            Some((bad, told)) => State::Back { bad, now: mine, said: told },
            None => State::Newest(if let Look::Looked(at) = look { Some(at) } else { None }),
        },
    });
    let unread = said.back.filter(|(_, read)| !read).map(|(bad, said)| State::Back { bad, now: mine, said });
    match said.new.map(State::New).or(unread) {
        Some(news) if news != under => State::Over(news.into(), under.into()),
        _ => under,
    }
}

/// How many the engine works for, and whether that is one. Their names are longer than the line.
fn on(runs: &Runs) -> (String, bool) {
    let many = |n: usize, one: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {one}s")),
    };
    let (threads, programs) = (runs.threads as usize, runs.programs.len());
    let both = [many(threads, "session"), many(programs, "program")];
    (both.into_iter().flatten().collect::<Vec<_>>().join(" and "), threads + programs == 1)
}

const NEWEST: &str = "Nova is up to date";

impl State {
    /// What the settings speak of.
    pub fn set(&self) -> &Self {
        if let Self::Over(_, under) = self { under } else { self }
    }

    /// For the line at the bottom, when it has to say anything, and for the settings. Whoever reads it knows whether there
    /// is anything to do: a button, or that it goes on by itself.
    pub fn says(&self) -> (Option<Say>, Say) {
        match self {
            Self::Over(news, under) => (news.says().0, under.says().1),
            Self::Copy => (None, say("This copy can't update itself", Does::Get)),
            Self::Off => (None, say("Updates are off", None)),
            Self::Newest(None) => (None, say("Not checked yet", Does::Check)),
            Self::Newest(Some(at)) => (None, Say { small: Some(Small::Ago(*at)), ..say(NEWEST, Does::Check) }),
            Self::Looks => (None, Say { small: Some(Small::Turns), ..say("Checking", None) }),
            Self::Comes(version, part) => (None, say(format!("Downloading {version}, {part}%"), None)),
            Self::Ready(version) => {
                let it = say(format!("Nova {version} is ready"), Does::Update);
                let keeps = Small::Under("Nova reopens where you left off. Agents keep working.");
                (Some(it.clone()), Say { small: Some(keeps), ..it })
            }
            Self::Waits { version, on, one, whom, said } => {
                let tip = Some(format!("{whom}. Updating now stops that."));
                let (short, long) = if on.is_empty() {
                    (format!("Finishing the update to {version}"), format!("Finishing the update to {version}"))
                } else {
                    let are = if *one { "is" } else { "are" };
                    let long = format!("{version} is installed. The update finishes when {on} {are} done");
                    (format!("{version} is waiting for {on}"), long)
                };
                let set = Say { tip, ..say(long, Does::Finish) };
                ((!said).then(|| Say { words: short, ..set.clone() }), set)
            }
            Self::New(version) => (Some(say(format!("Updated to {version}"), Does::News)), say(NEWEST, Does::Check)),
            Self::Away => (None, say("No connection. Nova tries again automatically", Does::Check)),
            Self::Refused { why, long } => {
                let set = say("Couldn't check for updates. Nova tries again automatically", Does::Check);
                let set = Say { tip: Some(why.clone()), ..set };
                (long.then(|| Say { words: "Update failed".into(), ..set.clone() }), set)
            }
            Self::Full(why) => {
                let it = Say { tip: Some(why.clone()), ..say("Not enough disk space for the update", Does::Check) };
                (Some(it.clone()), Say { small: Some(Small::Under("Free up disk space, then check again.")), ..it })
            }
            Self::Back { bad, now, said } => {
                let words = format!("{bad} didn't start, so {now} is back");
                let foot = (!said).then(|| say(words.clone(), Does::Seen));
                (foot, say(format!("{words}. You don't need to do anything."), Does::Tell))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V: Version = Version(0, 0, 8);

    /// What stands there, and after `;` the button.
    fn words(it: &Say) -> String {
        let small = match it.small {
            Some(Small::Under(it)) => format!(" ({it})"),
            Some(Small::Ago(_)) => " (ago)".into(),
            Some(Small::Turns) => " (turns)".into(),
            None => String::new(),
        };
        it.does.map_or(format!("{}{small}", it.words), |does| format!("{}{small}; {}", it.words, does.word()))
    }

    pub fn waits(threads: u32, programs: usize, said: bool) -> State {
        let runs = Runs { threads, programs: vec!["node".into(); programs] };
        let ((on, one), whom) = (super::on(&runs), "The update is waiting for One and Two".into());
        State::Waits { version: V, on, one, whom, said }
    }

    /// Every state, what the line at the bottom says of it, and what the settings say.
    fn all() -> Vec<(State, &'static str, &'static str)> {
        let refused = |long| State::Refused { why: nova_setup::No::Signature.to_string(), long };
        let back = |said| State::Back { bad: V, now: Version(0, 0, 7), said };
        let nothing = "Couldn't check for updates. Nova tries again automatically; Check";
        let two = "0.0.8 is installed. The update finishes when 2 sessions are done; Update now";
        let gone = "0.0.8 didn't start, so 0.0.7 is back. You don't need to do anything.; Report a problem";
        vec![
            (State::Copy, "", "This copy can't update itself; Download"),
            (State::Off, "", "Updates are off"),
            (State::Newest(None), "", "Not checked yet; Check"),
            (State::Newest(Some(5)), "", "Nova is up to date (ago); Check"),
            (State::Looks, "", "Checking (turns)"),
            (State::Comes(V, 40), "", "Downloading 0.0.8, 40%"),
            (
                State::Ready(V),
                "Nova 0.0.8 is ready; Update",
                "Nova 0.0.8 is ready (Nova reopens where you left off. Agents keep working.); Update",
            ),
            (waits(2, 0, false), "0.0.8 is waiting for 2 sessions; Update now", two),
            (waits(2, 0, true), "", two),
            (
                waits(0, 1, false),
                "0.0.8 is waiting for 1 program; Update now",
                "0.0.8 is installed. The update finishes when 1 program is done; Update now",
            ),
            (
                waits(0, 0, false),
                "Finishing the update to 0.0.8; Update now",
                "Finishing the update to 0.0.8; Update now",
            ),
            (State::New(V), "Updated to 0.0.8; What's new", "Nova is up to date; Check"),
            (State::Away, "", "No connection. Nova tries again automatically; Check"),
            (refused(false), "", nothing),
            (refused(true), "Update failed; Check", nothing),
            (
                State::Full("full".into()),
                "Not enough disk space for the update; Check",
                "Not enough disk space for the update (Free up disk space, then check again.); Check",
            ),
            (back(false), "0.0.8 didn't start, so 0.0.7 is back; OK", gone),
            (back(true), "", gone),
        ]
    }

    #[test]
    fn each_state_has_its_words_and_its_button_in_both_places() {
        for (state, foot, set) in all() {
            let (at_foot, at_set) = state.says();
            assert_eq!(at_foot.as_ref().map(words).unwrap_or_default(), foot, "{state:?}");
            assert_eq!(words(&at_set), set, "{state:?}");
        }
    }

    #[test]
    fn the_two_places_never_contradict_each_other_and_the_line_stays_short() {
        for (state, ..) in all() {
            let (Some(foot), set) = state.says() else { continue };
            assert!(foot.words.chars().count() <= 42, "{}", foot.words);
            assert!(foot.does.is_some(), "it is there because one can do something: {state:?}");
            match state {
                // Read and done there, and told to us here. What is new is only there for a moment.
                State::New(_) | State::Back { .. } => {}
                _ => assert_eq!((foot.does, &foot.tip), (set.does, &set.tip), "{state:?}"),
            }
            match state {
                State::Ready(_) | State::Full(_) => assert_eq!(foot.words, set.words),
                State::Back { .. } => assert!(set.words.starts_with(&foot.words)),
                _ => {}
            }
        }
    }

    #[test]
    fn whatever_the_line_at_the_bottom_says_is_not_quiet() {
        let some = Some(Runs { threads: 1, programs: vec![] });
        let lines = || {
            [Line::Nothing, Line::Ready(V), Line::Full(String::new()), Line::Refused { why: "x".into(), long: true }]
        };
        let looks = [Look::Not, Look::Looks, Look::Comes(V, 1), Look::Away, Look::Looked(5)];
        for (line, look) in lines().into_iter().flat_map(|_| lines()).zip(looks.into_iter().cycle()) {
            for (engine, new, back) in [
                (some.clone(), None, None),
                (None, Some(V), None),
                (None, None, Some((V, false))),
                (None, None, Some((V, true))),
                (None, None, None),
            ] {
                let line = match &line {
                    Line::Nothing => Line::Nothing,
                    Line::Ready(it) => Line::Ready(*it),
                    Line::Full(it) => Line::Full(it.clone()),
                    Line::Refused { why, long } => Line::Refused { why: why.clone(), long: *long },
                };
                let said = Said { line, look, engine, new, back, ..Said::default() };
                for looks in [None, Some(false), Some(true)] {
                    let foot = state(&said, looks, V, vec![]).says().0;
                    assert!(foot.is_none() || !quiet(&said), "{foot:?}");
                }
            }
        }
    }

    #[test]
    fn what_counts_most_is_said_when_several_are_true() {
        let runs = Runs { threads: 1, programs: vec!["node".into(), "top".into()] };
        let mut said = Said { engine: Some(runs), new: Some(V), ..Said::default() };
        let now = |said: &Said, looks| state(said, looks, V, vec!["Fix the login".into()]);
        said.line = Line::Ready(Version(0, 0, 9));
        assert_eq!(now(&said, Some(true)), State::Ready(Version(0, 0, 9)));
        said.line = Line::Nothing;
        // The engine of before works on, often for longer than this one is new.
        let State::Over(news, waits) = now(&said, None) else { panic!("what is new speaks at the bottom") };
        assert_eq!(*news, State::New(V));
        said.new = None;
        assert_eq!(now(&said, None), *waits, "after its ten seconds");
        said.new = Some(V);
        let State::Waits { on, one, whom, .. } = *waits else { panic!("a copy waits as well") };
        assert!(!one);
        assert_eq!(
            (&*on, &*whom),
            ("1 session and 2 programs", "The update is waiting for Fix the login, node and top")
        );
        said.engine = None;
        // For its ten seconds it speaks at the bottom, and the settings go on with what is so.
        said.look = Look::Looks;
        assert_eq!(now(&said, Some(true)), State::Over(State::New(V).into(), State::Looks.into()));
        let (foot, set) = now(&said, Some(false)).says();
        assert_eq!(
            (words(&foot.unwrap()), words(&set)),
            ("Updated to 0.0.8; What's new".into(), "Updates are off".into())
        );
        said.new = None;
        said.line = Line::Refused { why: "x".into(), long: true };
        said.look = Look::Looks;
        assert_eq!(now(&said, Some(true)), State::Looks);
        assert_eq!(now(&said, Some(false)), State::Off);
        assert_eq!(now(&said, None), State::Copy);
        // It did not open here, and a look finds nothing newer.
        (said.line, said.look, said.back) = (Line::Nothing, Look::Looked(5), Some((Version(0, 0, 9), false)));
        assert_eq!(now(&said, Some(true)), State::Back { bad: Version(0, 0, 9), now: V, said: false });
        said.back = None;
        assert_eq!(now(&said, Some(true)), State::Newest(Some(5)));
        // What lies ready is not taken away while a newer one comes.
        (said.line, said.look) = (Line::Ready(V), Look::Comes(Version(0, 0, 9), 40));
        assert_eq!(now(&said, Some(true)), State::Ready(V));
    }

    /// Whatever a look finds, and also when nobody looks.
    #[test]
    fn that_one_did_not_open_stays_at_the_bottom_until_it_was_read() {
        let bad = Version(0, 0, 9);
        let refused = |long| Line::Refused { why: "x".into(), long };
        let full = || Line::Full("x".into());
        for read in [false, true] {
            for (looks, line, look, set) in [
                (Some(false), Line::Nothing, Look::Not, "Updates are off"),
                (None, Line::Nothing, Look::Not, "This copy can't update itself; Download"),
                (Some(true), Line::Nothing, Look::Looks, "Checking (turns)"),
                (Some(true), Line::Nothing, Look::Away, "No connection. Nova tries again automatically; Check"),
                (
                    Some(true),
                    refused(false),
                    Look::Looked(5),
                    "Couldn't check for updates. Nova tries again automatically; Check",
                ),
                (
                    Some(true),
                    refused(true),
                    Look::Looked(5),
                    "Couldn't check for updates. Nova tries again automatically; Check",
                ),
                (
                    Some(true),
                    full(),
                    Look::Looked(5),
                    "Not enough disk space for the update (Free up disk space, then check again.); Check",
                ),
                (
                    Some(true),
                    Line::Nothing,
                    Look::Looked(5),
                    "0.0.9 didn't start, so 0.0.8 is back. You don't need to do anything.; Report a problem",
                ),
            ] {
                let said = Said { line, look, back: Some((bad, read)), ..Said::default() };
                let (foot, says) = state(&said, looks, V, vec![]).says();
                assert_eq!(words(&says), set);
                let foot = foot.as_ref().map(words).unwrap_or_default();
                assert_eq!(foot == "0.0.9 didn't start, so 0.0.8 is back; OK", !read, "{set}: {foot}");
            }
            // While the engine of before works on, and also when nothing is said of that any more.
            for told in [false, true] {
                let engine = Some(Runs { threads: 1, programs: vec![] });
                let said = Said { engine, told, back: Some((bad, read)), ..Said::default() };
                let (foot, says) = state(&said, Some(true), V, vec![]).says();
                assert_eq!(words(&says), "0.0.8 is installed. The update finishes when 1 session is done; Update now");
                let foot = foot.as_ref().map(words).unwrap_or_default();
                let waits = if told { "" } else { "0.0.8 is waiting for 1 session; Update now" };
                assert_eq!(foot, if read { waits } else { "0.0.9 didn't start, so 0.0.8 is back; OK" });
            }
            // One that is ready is the answer to it.
            let said = Said { line: Line::Ready(Version(0, 0, 10)), back: Some((bad, read)), ..Said::default() };
            assert_eq!(state(&said, Some(true), V, vec![]), State::Ready(Version(0, 0, 10)));
        }
    }
}
