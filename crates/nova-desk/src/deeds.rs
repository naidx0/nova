//! What an agent did beside what a person wants to see of it, in one line of words: what its commands were for, where that is
//! sure, and else only how many they were.

use crate::{
    View,
    command::{self, For},
    kept::{Kept, Known, came_wrong},
    words,
};
use nova_model::{Body, Call, CallState, Changes, Item, ItemId, LentId, Ms, Tool, tools::What, used};
use std::borrow::Cow;

/// What stands before a line of what goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uses {
    /// The key of its sign, empty for one that Nova does not know.
    Service(&'static str),
    Read,
    Write,
    Run,
    Search,
    Web,
    /// It did that with something in Nova.
    Deed(What),
}

/// One of the newest things that an agent does, in words of now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub id: ItemId,
    /// The place of the step whose words stand under it.
    pub n: u64,
    pub sign: Uses,
    /// The service that it uses for that.
    pub who: String,
    /// What it does, in words that stay when it is over.
    pub says: String,
    /// The part of these words that is the command itself, for the letters of code. Empty where a person has a word for it.
    pub code: String,
    pub runs: bool,
    /// It went wrong, and what it said of that: "2 failed". Empty for one that did not.
    pub wrong: String,
    /// Nothing put that right yet.
    pub broken: bool,
    /// What came of it, in a word or two: "46 passed", "3 matches". Empty where nothing is worth it.
    pub came: String,
    pub changes: Option<Changes>,
    pub since: Ms,
    /// What stands there: the last lines of a command, the first ones of a change, each with its sign, and of a search. How many
    /// more lines the change has.
    pub last: Vec<String>,
    /// The same lines of a command in the colours of its program: `nova_model::inks`. Empty where it gave none.
    pub inked: Vec<String>,
    /// Somebody opened it, and sees all of it.
    pub open: Option<Opened>,
    /// A press goes there instead of opening it.
    pub leads: Option<WayTo>,
    /// The whole address of what these words name short. Empty where they say all of it.
    pub whole: String,
    /// Its line says all that is known of it, and there is nothing to open.
    pub bare: bool,
}

/// Where the line of a step leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WayTo {
    /// What it opened, made or changed, and there the shapes that it drew.
    To(View, Option<Vec<String>>),
    /// A page where one has to sign in, on the computer that has it.
    Signs(View),
    /// In the words of a `Lead`.
    Words(String),
    /// A window of this computer that was lent.
    Lent(LentId),
}

/// As the row of a step that is over does.
fn leads(item: &Item) -> Option<WayTo> {
    let Body::Did(did) = &item.body else { return None };
    let to = did.thing.filter(|_| did.what != What::Removed);
    let to = to.map(if did.what == What::Plan { View::Plan } else { View::Thing });
    let shapes = did.drew.as_ref().map(|it| it.shapes.clone());
    let signs = did.sign_in == Some(true) && shapes.is_none();
    to.map(|to| if signs { WayTo::Signs(to) } else { WayTo::To(to, shapes) })
        .or_else(|| did.lent().map(WayTo::Lent))
        .or_else(|| did.leads.clone().map(WayTo::Words))
}

/// All of a step: the command or the file as its agent wrote it, and what came out until now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub whole: String,
    pub out: String,
}

impl Now {
    pub fn words(&self) -> &str {
        &self.says
    }

    /// Whether nothing but what it says is another one now, in as many lines. A step can say a thousand of them in a second, and
    /// each row that is another one costs a picture.
    pub(crate) fn only_says_more(&self, now: &Self) -> bool {
        let one = |a: &Option<Opened>, b: &Option<Opened>| match (a, b) {
            (Some(a), Some(b)) => (&a.whole, a.out.is_empty()) == (&b.whole, b.out.is_empty()),
            (a, b) => a.is_none() && b.is_none(),
        };
        self.runs
            && now.runs
            && self.last.len() == now.last.len()
            && one(&self.open, &now.open)
            && *now == Self { last: now.last.clone(), inked: now.inked.clone(), open: now.open.clone(), ..self.clone() }
    }
}

/// What came of a step, where that matters to who watches: how many tests passed, or that it was not done. Not how many lines it
/// read or found (#755, number 182). Which lines changed stands there by itself.
fn came(item: &Item) -> String {
    let call = match &item.body {
        Body::Call(call) => call,
        Body::Did(did) => return words::became(did).into(),
        _ => return String::new(),
    };
    match call.state {
        CallState::Running => String::new(),
        CallState::Refused if call.is_in_nova() => words::KEPT.into(),
        CallState::Refused => words::NOT_ALLOWED.into(),
        // It ran, and nobody stopped it: a clock was over.
        CallState::CutOff if call.is_by_the_clock() => call.result.clone(),
        CallState::CutOff => words::HALTED.into(),
        CallState::Failed if found_nothing(call) => String::new(),
        _ if crate::story::failed(item) => came_wrong(item),
        CallState::Done | CallState::Failed => {
            crate::story::counted(call.own_result().trim(), "passed").unwrap_or_default()
        }
    }
}

/// What a run of the tests said, and whether some of them fail: "48 tests passed", "1 test fails". Nothing for all else, and
/// for one that did not come to its end.
pub(crate) fn tested(item: &Item, kept: &Kept) -> Option<(bool, String)> {
    let Body::Call(call) = &item.body else { return None };
    let ended = matches!(call.state, CallState::Done | CallState::Failed);
    if !ended || kept.get(item).what != For::Tests {
        return None;
    }
    let many = |what| {
        let it = crate::story::counted(call.own_result(), what)?;
        it.split(' ').next()?.parse::<usize>().ok()
    };
    if crate::story::failed(item) {
        let says = match many(words::FAILED).filter(|n| *n > 0) {
            Some(1) => "1 test failed".into(),
            Some(n) => format!("{n} tests failed"),
            None => "Tests failed".into(),
        };
        return Some((true, says));
    }
    let passed =
        many("passed").map_or_else(|| "Tests passed".into(), |n| words::many(n, "test passed", "tests passed"));
    Some((false, passed))
}

/// A step in few words, the same from its first moment to its last: "Read till.ts", "Run tests" (#755, number 182). This is
/// the one place where they stand. Nothing for who was asked to help, who has a line of their own.
pub(crate) fn says(call: &Call) -> Option<String> {
    says_of(call, if call.tool == Tool::Run { command::read(&call.target).what } else { For::Other })
}

fn says_of(call: &Call, what: For) -> Option<String> {
    let of = call.target.lines().next().unwrap_or_default().trim();
    // Of one that Nova does in its own place the line says that.
    if call.is_in_nova() {
        return Some(words::line(call));
    }
    let named = |some: &str| {
        let thing = words::short(&call.tool, &call.target);
        let verb = words::verb(&call.tool, CallState::CutOff);
        format!("{verb} {}", if thing.is_empty() { some } else { &*thing }).trim().to_owned()
    };
    Some(match &call.tool {
        Tool::Agent => return None,
        Tool::Other(name) if let Some((_, place, used)) = used::service(name) => used.does(&place, of),
        _ if let Some(why) = words::purpose(call) => why.into(),
        Tool::Read | Tool::Write => named("a file"),
        Tool::Search => match words::searched_in("", &call.target) {
            it if it.is_empty() => "Search the project".into(),
            it => format!("Search{it}"),
        },
        Tool::Web if !of.is_empty() && !of.contains("://") => format!("Search the web for {of}"),
        Tool::Web => named("a page"),
        Tool::Other(_) => named(""),
        Tool::Run => match what {
            For::Tests => "Run tests".into(),
            For::Build => "Build the project".into(),
            For::Packages => "Install packages".into(),
            For::Git => "Use Git".into(),
            For::Search => "Search the project".into(),
            For::Script | For::Other => match nova_model::shown_command(&call.target) {
                itself if itself.is_empty() => "Use the terminal".into(),
                itself => itself,
            },
        },
    })
}

/// `what`: what its command is for. Whether it went wrong is not said yet: that is so only while nothing put it right.
pub(crate) fn now(item: &Item, what: For) -> Option<Now> {
    let (mut sign, mut who, mut runs) = (Uses::Run, String::new(), false);
    let says = match &item.body {
        Body::Call(call) => {
            runs = call.state == CallState::Running;
            sign = match &call.tool {
                Tool::Read => Uses::Read,
                Tool::Write => Uses::Write,
                Tool::Run => Uses::Run,
                Tool::Search => Uses::Search,
                Tool::Web => Uses::Web,
                Tool::Other(name) => {
                    who = used::service(name).map_or_else(String::new, |it| it.1);
                    Uses::Service(used::used(name).service.unwrap_or_default())
                }
                Tool::Agent => return None,
            };
            let says = says_of(call, what)?;
            // Its name stands before these words already.
            let bare = says.strip_suffix(&format!(" in {who}")).filter(|it| !who.is_empty() && !it.is_empty());
            bare.map_or_else(|| says.clone(), Into::into)
        }
        Body::Did(did) => {
            sign = Uses::Deed(did.what);
            format!("{} {}", words::does(did), words::named(did))
        }
        _ => return None,
    };
    let changes = if let Body::Call(call) = &item.body { words::lines_of(call) } else { None };
    let changes = changes.filter(|it| it.added + it.removed > 0);
    let code = match &item.body {
        Body::Call(call) if call.tool == Tool::Run && says == nova_model::shown_command(&call.target) => says.clone(),
        _ => String::new(),
    };
    let came = came(item);
    let (wrong, last) = (String::new(), vec![]);
    let (broken, open) = (false, None);
    Some(Now {
        id: item.id,
        n: item.n,
        sign,
        who,
        says,
        code,
        runs,
        wrong,
        broken,
        came,
        changes,
        since: item.at,
        last,
        inked: vec![],
        open,
        leads: leads(item),
        whole: match &item.body {
            Body::Did(did) if words::without_scheme(did.called()).is_some() => did.called().into(),
            _ => String::new(),
        },
        bare: matches!(&item.body, Body::Did(did) if did.no.is_none() || did.found_nothing()),
    })
}

/// A program that searches ends with 1 when there is nothing to find.
pub(crate) fn found_nothing(call: &Call) -> bool {
    call.tool == Tool::Run
        && call.result.trim() == "exit 1"
        && call.out.trim().is_empty()
        && command::only_searches(&call.target)
}

/// A line for this step, which stays where it is until its turn is put away. `broken`: it went wrong and nothing put it right.
pub(crate) fn step(item: &Item, kept: &Kept, broken: bool, open: bool) -> Option<Now> {
    let known = kept.get(item);
    let mut it = known.now.as_deref().cloned().or_else(|| now(item, known.what))?;
    if broken || crate::story::failed(item) {
        let why = if let Body::Did(did) = &item.body { words::why(did) } else { None };
        (it.wrong, it.came) = (why.map_or_else(|| came_wrong(item), Into::into), String::new());
    }
    // What a command says stands under it while it runs, and why it failed for as long as its line stands there.
    // Who opened it has all of that.
    if !open && (it.runs || !it.wrong.is_empty()) {
        prints(&mut it, item);
        // What stands at the right already is not said under it again.
        let many = it.last.len();
        it.last.retain(|line| line.trim() != it.wrong);
        if it.last.len() < many {
            it.inked = inked(item, &it.last);
        }
    }
    it.broken = broken;
    let all = match &item.body {
        Body::Call(call) => Some((&*call.target, &*call.out)),
        Body::Did(did) => Some((&*did.name, did.no.as_deref().filter(|_| !did.found_nothing()).unwrap_or_default())),
        _ => None,
    };
    it.open =
        all.filter(|_| open).map(|(whole, out)| Opened { whole: whole.trim().into(), out: out.trim_end().into() });
    Some(it)
}

/// What it said last stands under it.
pub(crate) fn prints(it: &mut Now, item: &Item) {
    it.last = lines(item);
    it.inked = inked(item, &it.last);
}

/// A command of at most so many letters is a name.
const NAMED: usize = 40;

/// Whether a person reads this command as a name. Several in one line of a shell have none.
pub(crate) fn is_a_name(command: &str) -> bool {
    let command = command.trim();
    !command.is_empty()
        && !command.contains(['|', '&', ';', '>', '<', '$', '`', '\n'])
        && command.chars().count() <= NAMED
}

/// So many lines of what a step said that failed stand under it. An engine sends a phone as many (`Item::cut`), and it says the same there.
const LINES: usize = 4;

/// Of a command its newest line, and of one that failed the last of them from the first on that is not well, for they say why. They
/// stand there without a press, so they hold no key.
fn lines(item: &Item) -> Vec<String> {
    let Body::Call(call) = &item.body else { return vec![] };
    if call.tool != Tool::Run {
        return vec![];
    }
    let many = if crate::story::failed(item) { LINES } else { 1 };
    let mut last: Vec<_> = call.out.lines().rev().filter(|it| !it.trim().is_empty()).take(many).collect();
    last.reverse();
    let went_well = |line: &&&str| ["ok ", "✓", "✔", "PASS"].iter().any(|it| line.trim_start().starts_with(it));
    let well = last.iter().take_while(went_well).count();
    last.drain(..if well < last.len() { well } else { 0 });
    nova_model::shown_lines(&call.out, last.into_iter().map(str::trim_end))
}

/// The colours of these lines, when they are those that its program coloured. One that is shown without its key has none.
fn inked(item: &Item, last: &[String]) -> Vec<String> {
    let Body::Call(call) = &item.body else { return vec![] };
    let bare = |line: &String| nova_model::inks(line).iter().map(|it| it.1).collect::<String>();
    let all: Vec<_> = call.out.lines().rev().filter(|it| !it.trim().is_empty()).take(last.len()).collect();
    let Some(before) = call.inked.len().checked_sub(all.len()) else { return vec![] };
    let inks = &call.inked[before..];
    let same =
        !inks.is_empty() && inks.iter().zip(all.iter().rev()).all(|(ink, line)| line.starts_with(bare(ink).trim_end()));
    if call.tool != Tool::Run || !same {
        return vec![];
    }
    let plain = all.iter().rev().zip(last).map(|(line, shown)| line.trim_end() == shown);
    let of = |((ink, plain), shown): ((&String, bool), &String)| if plain { ink.clone() } else { shown.clone() };
    inks.iter().zip(plain).zip(last).map(of).collect()
}

fn many(says: &str, n: usize) -> String {
    if n > 1 { format!("{says} {n} times") } else { says.into() }
}

/// So many parts has the one line, with the one for all that has no name.
const PARTS: usize = 3;

/// What a step counts as in the one line.
#[derive(Clone, Copy)]
enum Counts<'a> {
    Refused,
    /// It only looked in a service.
    Looked,
    Tool(&'a Tool),
    Command(For),
    /// A command that did not come to its end, or not yet: it still runs.
    Ended {
        no: bool,
    },
    /// It looked for something that is not there.
    Missed,
    Did(What),
}

impl<'a> Counts<'a> {
    /// Nothing: what it did in its place says it.
    fn of(item: &'a Item, known: &Known) -> Option<Self> {
        Some(match &item.body {
            Body::Call(call) if call.is_in_nova() => return None,
            Body::Call(call) if call.is_refused() => Self::Refused,
            Body::Call(_) if known.looks.is_some() => Self::Looked,
            Body::Call(call) => match call.tool {
                Tool::Run => match call.state {
                    _ if matches!(known.what, For::Script | For::Other) => Self::Command(known.what),
                    CallState::Running => Self::Ended { no: false },
                    CallState::CutOff => Self::Ended { no: true },
                    _ => Self::Command(known.what),
                },
                Tool::Search => Self::Command(For::Search),
                _ => Self::Tool(&call.tool),
            },
            Body::Did(_) if crate::chat::is_blank(item) => return None,
            Body::Did(did) if words::missed(did) => Self::Missed,
            Body::Did(did) => Self::Did(did.what),
            _ => return None,
        })
    }

    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Refused, Self::Refused) | (Self::Looked, Self::Looked) | (Self::Missed, Self::Missed) => true,
            (Self::Tool(a), Self::Tool(b)) => words::is_same(a, b),
            (Self::Command(a), Self::Command(b)) => a == b,
            (Self::Did(a), Self::Did(b)) => a == b,
            (Self::Ended { no: a }, Self::Ended { no: b }) => a == b,
            _ => false,
        }
    }

    /// What counts most stands first. Nothing: it has no name that says anything.
    fn place(self) -> Option<usize> {
        Some(match self {
            Self::Command(For::Script | For::Other) => return None,
            Self::Refused => 0,
            Self::Looked => 1,
            Self::Tool(Tool::Other(_)) => 2,
            Self::Command(For::Tests) => 3,
            Self::Command(For::Build) => 4,
            Self::Ended { .. } => 5,
            Self::Tool(Tool::Write) => 6,
            Self::Did(_) | Self::Missed => 7,
            Self::Command(For::Search) => 8,
            Self::Tool(_) => 9,
            Self::Command(For::Packages) => 10,
            Self::Command(For::Git) => 11,
        })
    }

    fn says(self, all: &[&Item], kept: &Kept) -> String {
        let n = all.len();
        match self {
            Self::Refused => format!("{} not allowed", words::many(n, "step", "steps")),
            Self::Ended { no: true } => format!("{} {}", words::many(n, "step", "steps"), words::HALTED),
            Self::Ended { no: false } => format!("{} still running", words::many(n, "step", "steps")),
            Self::Looked => {
                let mut places: Vec<String> = vec![];
                for it in all.iter().filter_map(|i| kept.get(i).into_owned().looks) {
                    if !places.contains(&it) {
                        places.push(it);
                    }
                }
                let last = places.pop().unwrap_or_default();
                let more = if places.is_empty() { String::new() } else { format!("{} and ", places.join(", ")) };
                format!("looked in {more}{last}")
            }
            Self::Command(For::Tests) => many("ran tests", n),
            Self::Command(For::Build) => many("built the project", n),
            Self::Command(For::Packages) => "installed packages".into(),
            Self::Command(For::Git) => many("used Git", n),
            Self::Command(_) => many("searched", n),
            Self::Tool(_) | Self::Did(_) | Self::Missed => {
                let says = words::activity(all.iter().copied(), false);
                let first = says.chars().next().map_or(0, char::len_utf8);
                // "ChatGPT" and the like stand behind their verb, so the first word is always one.
                says[..first].to_lowercase() + &says[first..]
            }
        }
    }
}

/// Where it only looked, by the name of that place.
pub(crate) fn looked(item: &Item) -> Option<String> {
    let Body::Call(Call { tool: Tool::Other(name), .. }) = &item.body else { return None };
    used::service(name).filter(|it| it.2.looks()).map(|it| it.1)
}

/// In words what these were, and at the right edge what came of them. `wrong`: all of them went wrong.
pub(crate) fn quiet(items: &[&Item], wrong: bool, kept: &Kept) -> (String, String) {
    let call = |i: &&&Item| matches!(i.body, Body::Call(_));
    let figure = if wrong {
        items.iter().rev().find(call).map(|i| came_wrong(i))
    } else {
        items.iter().rev().filter(call).find_map(|i| match kept.get(i) {
            Cow::Borrowed(it) => it.figure.clone(),
            Cow::Owned(it) => it.figure,
        })
    };
    let figure = figure.unwrap_or_default();
    // One that says what it is for says it best.
    if let [one] = items
        && let Some(why) = crate::story::why(one)
    {
        return (why.to_owned(), figure);
    }
    let mut parts: Vec<(Counts, Vec<&Item>)> = vec![];
    for item in items.iter().copied() {
        let Some(is) = Counts::of(item, &kept.get(item)) else { continue };
        match parts.iter_mut().find(|it| it.0.is(is)) {
            Some(it) => it.1.push(item),
            None => parts.push((is, vec![item])),
        }
    }
    if parts.is_empty() {
        return (words::activity(items.iter().copied(), false), figure);
    }
    let all: usize = parts.iter().map(|it| it.1.len()).sum();
    parts.retain(|it| it.0.place().is_some());
    parts.sort_by_key(|it| it.0.place());
    let named: usize = parts.iter().map(|it| it.1.len()).sum();
    // The rest is one part as well.
    parts.truncate(if parts.len() > PARTS || named < all { PARTS - 1 } else { PARTS });
    let more = all - parts.iter().map(|it| it.1.len()).sum::<usize>();
    let says = parts.iter().map(|it| it.0.says(&it.1, kept)).collect::<Vec<_>>().join(", ");
    let says = match (says.is_empty(), more) {
        // What failed is not more of anything.
        (true, _) if wrong => words::many(more, "step", "steps"),
        (true, _) => words::many(more, "more step", "more steps"),
        (_, 0) => says,
        _ => format!("{says} and {}", words::many(more, "more step", "more steps")),
    };
    (words::capital(&says), figure)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(items: &[&Item], wrong: bool) -> (String, String) {
        super::quiet(items, wrong, &Kept::default())
    }

    fn ran(target: &str) -> Item {
        Item {
            body: Body::Call(Call {
                tool: Tool::Run,
                target: target.into(),
                state: CallState::Done,
                ..Call::default()
            }),
            id: nova_model::ItemId::new(),
            thing: nova_model::ThingId::new(),
            n: 1,
            rev: 1,
            at: 1,
            run: None,
            stands: None,
        }
    }

    /// Why it failed begins with the first line that is not well, and a command that runs says its newest one.
    #[test]
    fn what_stands_under_a_step_is_its_newest_line_or_why_it_failed() {
        let of = |tool, state, out: &str| {
            let mut it = ran("npm test");
            if let Body::Call(call) = &mut it.body {
                (call.tool, call.state, call.out) = (tool, state, out.into());
            }
            step(&it, &Kept::default(), false, false).unwrap().last
        };
        let out = "ok 1 - adds\nok 2 - takes\nnot ok 3 - ends\n  expected 10.00, got 9.99\n\n";
        assert_eq!(of(Tool::Run, CallState::Running, out), ["  expected 10.00, got 9.99"]);
        assert_eq!(of(Tool::Run, CallState::Failed, out), ["not ok 3 - ends", "  expected 10.00, got 9.99"]);
        assert_eq!(of(Tool::Run, CallState::Failed, "ok 1\nok 2"), ["ok 1", "ok 2"], "better than nothing");
        assert_eq!(
            of(Tool::Run, CallState::Failed, "1\n2\n3\n4\n5\n6"),
            ["3", "4", "5", "6"],
            "as many as a phone gets"
        );
        assert!(of(Tool::Run, CallState::Done, out).is_empty(), "what came of it stands at the right");
        assert!(of(Tool::Read, CallState::Running, out).is_empty(), "what was read is for the agent");
    }

    #[test]
    fn tests_of_which_some_failed_do_not_say_how_many_passed() {
        let says = |results: &[&str]| {
            let mut all: Vec<_> = results.iter().map(|_| ran("npm test")).collect();
            for (item, result) in all.iter_mut().zip(results) {
                if let Body::Call(call) = &mut item.body {
                    call.result = (*result).into();
                }
            }
            quiet(&all.iter().collect::<Vec<_>>(), false).1
        };
        assert_eq!(says(&["46 passed, 2 failed"]), "2 failed");
        assert_eq!(says(&["46 passed, 2 failed", "48 passed, 0 failed"]), "48 passed", "the newest counts");
        assert_eq!(says(&["12 passed"]), "12 passed");
    }

    /// "Ran the tests" says that they came to an end.
    #[test]
    fn what_still_runs_or_was_stopped_is_not_said_as_done() {
        let is = |target: &str, state| {
            let mut it = ran(target);
            if let Body::Call(call) = &mut it.body {
                call.state = state;
            }
            it
        };
        for (all, says) in [
            (&[("npm test", CallState::Running)][..], "1 step still running"),
            (&[("npm test", CallState::CutOff)], "1 step stopped"),
            (&[("npm test", CallState::Done), ("npm run build", CallState::CutOff)], "Ran tests, 1 step stopped"),
            (&[("ls", CallState::Done), ("npm test", CallState::Running)], "1 step still running and 1 more step"),
            (&[("npm test", CallState::Failed)], "Ran tests"),
        ] {
            let all: Vec<_> = all.iter().map(|it| is(it.0, it.1)).collect();
            assert_eq!(quiet(&all.iter().collect::<Vec<_>>(), false).0, says);
        }
    }

    #[test]
    fn a_command_is_said_by_what_it_is_for_only_where_that_is_sure() {
        let says = |all: &[&str]| {
            let all: Vec<_> = all.iter().map(|it| ran(it)).collect();
            quiet(&all.iter().collect::<Vec<_>>(), false).0
        };
        for (command, words) in [
            ("npm test -- receipt 2>&1 | tail -20", "Ran tests"),
            ("cd shop && CI=1 npm run test:unit", "Ran tests"),
            ("cargo nextest run -p till", "Ran tests"),
            ("npm run build", "Built the project"),
            ("git diff --stat && git diff src/a.ts", "Used Git"),
            ("rg -n \"npm test\" src", "Searched"),
            ("node scripts/export.mjs --month 11", "1 more step"),
            ("npm ci", "Installed packages"),
            // These could be anything.
            ("node -e \"test()\"", "1 more step"),
            ("npm test; rm -rf dist", "1 more step"),
            ("./test", "1 more step"),
            ("sleep 5", "1 more step"),
            // What takes what was found can do anything with it.
            ("rg -l old src | xargs rm", "1 more step"),
            ("rg -l old src | xargs sed -i s/old/new/", "1 more step"),
            ("grep -r old . | sed -i s/a/b/ notes", "1 more step"),
            ("rg old || rm -rf src", "1 more step"),
            ("npm test & rm -rf dist", "1 more step"),
            ("rg \"$(rm -rf dist)\" src", "1 more step"),
            ("rg 'never closed | xargs rm", "1 more step"),
            // Signs in quotes part nothing.
            ("rg -n \"old|new; rm\" src | sort | head -5", "Searched"),
            ("rg old src | sed -n 1,20p", "Searched"),
            ("npm test 2>&1 || true", "Ran tests"),
        ] {
            assert_eq!(says(&[command]), words, "{command}");
        }
        assert_eq!(
            says(&["npm test", "ls", "npm test", "git add a", "pwd"]),
            "Ran tests 2 times, used Git and 2 more steps"
        );
        // What counts comes first, and at most three parts.
        let many = [
            "rg a",
            "node a.mjs",
            "git add a",
            "node b.mjs",
            "ls",
            "rg b",
            "git status",
            "npm ci",
            "pwd",
            "npm test",
            "npm run build",
        ];
        assert_eq!(says(&many), "Ran tests, built the project and 9 more steps");
        assert_eq!(says(&["ls", "node a.mjs", "pwd", "cat a"]), "4 more steps");
        assert_eq!(says(&["npm test", "npm run build", "npm test"]), "Ran tests 2 times, built the project");
    }

    /// Of the second reader: what is said is what was done, for each line that is not so one by one.
    #[test]
    fn reader_a_command_never_says_what_it_did_not_do() {
        let mut wrong = vec![];
        for (command, never) in [
            ("cargo nextest list", "Ran tests"),
            ("cargo test --no-run", "Ran tests"),
            ("pytest --collect-only", "Ran tests"),
            ("npx playwright test --list", "Ran tests"),
            ("npx jest --init", "Ran tests"),
            ("npm run test:reset-db", "Ran tests"),
            ("npm run build:clean", "Built the project"),
            ("xcodebuild test -scheme Shop", "Built the project"),
            ("xcodebuild -list", "Built the project"),
            ("xcodebuild clean", "Built the project"),
            ("echo '{}' > src/config.json && npm test", "Ran tests"),
            ("echo x > .env; npm test", "Ran tests"),
            ("rg TODO src > TODO.md", "Searched"),
            ("grep -v KEY .env > .env.new", "Searched"),
            ("rg old src | sort > list.txt", "Searched"),
            ("rg -l old | sed -Ei s/a/b/ notes.md", "Searched"),
            ("npm test -- a &rm -rf dist", "Ran tests"),
            ("npm ci --dry-run", "Installed packages"),
        ] {
            let says = quiet(&[&ran(command)], false).0;
            if says == never {
                wrong.push(format!("{command}: {says}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    fn went(mut item: Item, tool: Tool, state: CallState, result: &str) -> Item {
        if let Body::Call(call) = &mut item.body {
            (call.tool, call.state, call.result) = (tool, state, result.into());
        }
        item
    }

    /// Of the second reader: something failed, and only something else went well after it.
    #[test]
    fn reader_what_failed_is_put_right_only_by_the_same_one() {
        let linear = || Tool::Other("mcp__linear__create_issue".into());
        let mut wrong = vec![];
        for (tool, failed, well) in [
            (Tool::Run, "npm run build", "npm run lint"),
            (Tool::Run, "node scripts/deploy.mjs", "node scripts/list.mjs"),
            (Tool::Run, "cargo test -p till", "cargo test -p shop"),
            (Tool::Run, "git push", "git status"),
            (Tool::Run, "npm run build && ./deploy.sh", "npm run build && ./list.sh"),
            (Tool::Run, "npm run build | tail -5", "npm run lint | tail -5"),
            (Tool::Write, "src/a.ts", "src/b.ts"),
            (Tool::Read, "src/a.ts", "src/b.ts"),
            (linear(), "Receipt is short", "Print is slow"),
            (Tool::Agent, "Check the shop", "Check the till"),
            (Tool::Agent, "", ""),
        ] {
            let all = [
                went(ran(failed), tool.clone(), CallState::Failed, "exit 2"),
                went(ran(well), tool.clone(), CallState::Done, ""),
            ];
            if crate::story::still_wrong(all.iter()).is_empty() {
                wrong.push(format!("{tool:?}: {failed:?} counts as put right by {well:?}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
