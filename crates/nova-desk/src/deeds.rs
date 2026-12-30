//! What an agent did beside what a person wants to see of it, in one line of words: what its commands were for, where that is
//! sure, and else only how many they were.

use crate::{
    command::{self, For},
    kept::{Kept, Known, came_wrong},
    words,
};
use nova_model::{Body, Call, CallState, Item, ItemId, Tool, tools::What, used};
use std::borrow::Cow;
use std::collections::HashSet;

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
    Deed,
}

/// One of the newest things that an agent does, in words of now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Now {
    pub id: ItemId,
    pub sign: Uses,
    /// The service that it uses for that.
    pub who: String,
    pub says: String,
    pub runs: bool,
    /// It went wrong, and what it said of that: "2 failed". Empty for one that did not.
    pub wrong: String,
}

/// So many lines say what goes on.
const LINES: usize = 3;

/// `what`: what its command is for. Whether it went wrong is not said yet: that is so only while nothing put it right.
pub(crate) fn now(item: &Item, what: For) -> Option<Now> {
    let (mut sign, mut who, mut runs) = (Uses::Deed, String::new(), false);
    let says = match &item.body {
        Body::Call(call) => {
            runs = call.state == CallState::Running;
            let of = call.target.lines().next().unwrap_or_default().trim();
            let line = || words::line(&Call { state: CallState::Running, ..call.clone() });
            sign = match &call.tool {
                Tool::Read => Uses::Read,
                Tool::Write => Uses::Write,
                Tool::Run => Uses::Run,
                Tool::Search => Uses::Search,
                Tool::Web => Uses::Web,
                Tool::Other(name) => Uses::Service(used::used(name).service.unwrap_or_default()),
                Tool::Agent => return None,
            };
            match &call.tool {
                Tool::Other(name) if let Some((_, place, used)) = used::service(name) => {
                    let says = used.now(&place, of);
                    who = place;
                    says
                }
                _ if let Some(why) = words::purpose(call) => why.into(),
                Tool::Write if !of.is_empty() => format!("Working in {}", words::short(&call.tool, &call.target)),
                Tool::Search if !of.is_empty() => format!("Searching the project for {of}"),
                Tool::Run => match what {
                    For::Tests => "Running the tests",
                    For::Build => "Building it",
                    For::Packages => "Installing packages",
                    For::Git => "Using Git",
                    For::Search => "Searching the project",
                    For::Script => "Running a script",
                    For::Other => "Working in the terminal",
                }
                .into(),
                _ => line(),
            }
        }
        Body::Did(did) => format!("{} {}", did.now().unwrap_or_else(|| did.verb()), words::named(did)),
        _ => return None,
    };
    Some(Now { id: item.id, sign, who, says, runs, wrong: String::new() })
}

/// A program that searches ends with 1 when there is nothing to find.
pub(crate) fn found_nothing(call: &Call) -> bool {
    call.tool == Tool::Run
        && call.result.trim() == "exit 1"
        && call.out.trim().is_empty()
        && command::only_searches(&call.target)
}

/// A line, the item that has its name, and all that it stands for.
type Stands<'a> = (Cow<'a, Known>, ItemId, Vec<&'a Item>);

/// The newest lines of these, and whether they are the same with whatever stood before.
fn lines<'a>(items: &[&'a Item], kept: &'a Kept) -> (Vec<Stands<'a>>, bool) {
    let mut all: Vec<(Stands, bool)> = vec![];
    let mut full = false;
    for item in items.iter().copied() {
        let known = kept.get(item);
        let Some(it) = &known.now else { continue };
        let same = |had: &(Stands, _)| had.0.0.now.as_ref().is_some_and(|had| had.says == it.says && had.who == it.who);
        let ((id, mut of), sure) = match all.iter().position(same) {
            Some(at) => {
                let ((_, id, of), sure) = all.remove(at);
                ((id, of), sure)
            }
            None => ((item.id, vec![]), full),
        };
        of.push(item);
        all.push(((known, id, of), sure));
        full |= all.len() == LINES;
        // What went up is counted there, and never comes back down.
        if all.len() > LINES {
            all.remove(0);
        }
    }
    let sure = full && all.iter().all(|it| it.1);
    (all.into_iter().map(|it| it.0).collect(), sure)
}

/// The newest of these in words that all differ, and the items that they stand for. The same once more moves its line to the
/// newest place. `wrong`: what failed and nothing put right. A line that stands for one of those says so, also when another
/// one with the same words went well.
pub(crate) fn newest(items: &[&Item], kept: &Kept, wrong: &HashSet<ItemId>) -> (Vec<Now>, Vec<ItemId>) {
    // What was long ago says nothing any more once each line began after others had taken all the places.
    let mut many = 32;
    let all = loop {
        let from = items.len().saturating_sub(many);
        let (all, sure) = lines(&items[from..], kept);
        if sure || from == 0 {
            break all;
        }
        many *= 4;
    };
    let of = all.iter().flat_map(|it| it.2.iter().map(|i| i.id)).collect();
    let line = |(known, id, of): Stands| {
        let bad = of.iter().rev().find(|i| wrong.contains(&i.id));
        Some(Now { id, wrong: bad.map_or_else(String::new, |i| came_wrong(i)), ..known.into_owned().now? })
    };
    (all.into_iter().filter_map(line).collect(), of)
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
            Self::Command(For::Tests) => many("ran the tests", n),
            Self::Command(For::Build) => many("built it", n),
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

    /// What went up to the quiet line stays there, and what still stands under it is not counted yet.
    #[test]
    fn of_the_newest_no_two_say_the_same_and_what_went_up_stays_there() {
        let all = [
            "npm test",
            "rg a",
            "npm test",
            "git diff",
            "npm run build",
            "npm test",
            "ls",
            "rg b",
            "rg c",
            "npm test",
            "git add a",
            "git commit -m b",
            "npm ci",
            "ls",
            "npm test",
        ];
        let all: Vec<_> = all.iter().map(|it| ran(it)).collect();
        let mut up: Vec<ItemId> = vec![];
        for n in 1..=all.len() {
            let items: Vec<_> = all[..n].iter().collect();
            let (lines, of) = newest(&items, &Kept::default(), &HashSet::new());
            let says: std::collections::HashSet<_> = lines.iter().map(|it| &it.says).collect();
            assert!(says.len() == lines.len() && lines.len() <= LINES, "{lines:?}");
            assert_eq!(
                lines.last().map(|it| it.says.clone()),
                now(items[n - 1], Known::of(items[n - 1]).what).map(|it| it.says),
                "the newest is last"
            );
            let new: Vec<_> = items.iter().map(|i| i.id).filter(|it| !of.contains(it)).collect();
            assert!(up.iter().all(|it| new.contains(it)), "after {n} one came back down");
            up = new;
        }
        assert!(up.len() > 5);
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
            (&[("npm test", CallState::Done), ("npm run build", CallState::CutOff)], "Ran the tests, 1 step stopped"),
            (&[("ls", CallState::Done), ("npm test", CallState::Running)], "1 step still running and 1 more step"),
            (&[("npm test", CallState::Failed)], "Ran the tests"),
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
            ("npm test -- receipt 2>&1 | tail -20", "Ran the tests"),
            ("cd shop && CI=1 npm run test:unit", "Ran the tests"),
            ("cargo nextest run -p till", "Ran the tests"),
            ("npm run build", "Built it"),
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
            ("npm test 2>&1 || true", "Ran the tests"),
        ] {
            assert_eq!(says(&[command]), words, "{command}");
        }
        assert_eq!(
            says(&["npm test", "ls", "npm test", "git add a", "pwd"]),
            "Ran the tests 2 times, used Git and 2 more steps"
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
        assert_eq!(says(&many), "Ran the tests, built it and 9 more steps");
        assert_eq!(says(&["ls", "node a.mjs", "pwd", "cat a"]), "4 more steps");
        assert_eq!(says(&["npm test", "npm run build", "npm test"]), "Ran the tests 2 times, built it");
    }

    /// Of the second reader: what is said is what was done, for each line that is not so one by one.
    #[test]
    fn reader_a_command_never_says_what_it_did_not_do() {
        let mut wrong = vec![];
        for (command, never) in [
            ("cargo nextest list", "Ran the tests"),
            ("cargo test --no-run", "Ran the tests"),
            ("pytest --collect-only", "Ran the tests"),
            ("npx playwright test --list", "Ran the tests"),
            ("npx jest --init", "Ran the tests"),
            ("npm run test:reset-db", "Ran the tests"),
            ("npm run build:clean", "Built it"),
            ("xcodebuild test -scheme Shop", "Built it"),
            ("xcodebuild -list", "Built it"),
            ("xcodebuild clean", "Built it"),
            ("echo '{}' > src/config.json && npm test", "Ran the tests"),
            ("echo x > .env; npm test", "Ran the tests"),
            ("rg TODO src > TODO.md", "Searched"),
            ("grep -v KEY .env > .env.new", "Searched"),
            ("rg old src | sort > list.txt", "Searched"),
            ("rg -l old | sed -Ei s/a/b/ notes.md", "Searched"),
            ("npm test -- a &rm -rf dist", "Ran the tests"),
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
