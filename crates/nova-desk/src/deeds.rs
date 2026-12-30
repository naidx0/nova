//! What an agent did beside what a person wants to see of it, in one line of words: what its commands were for, where that is
//! sure, and else only how many they were.

use crate::{story::counted, words};
use nova_model::{Body, Call, CallState, Item, ItemId, Tool, tools::What, used};

#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Tests,
    Build,
    Packages,
    Git,
    Search,
    Script,
    Other,
}

/// What one part of a command is for. Nothing: it only goes somewhere, waits or says something.
fn of_part(part: &str) -> Option<For> {
    let mut words = part.split_whitespace().skip_while(|it| {
        it.split_once('=').is_some_and(|(name, _)| name.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
            || ["env", "time", "npx", "bunx", "uvx"].contains(it)
    });
    let program = words.next()?.rsplit('/').next().unwrap_or_default();
    let mut rest = words.filter(|it| !it.starts_with('-'));
    let (first, second) = (rest.next().unwrap_or_default(), rest.next().unwrap_or_default());
    // "npm run test:unit" is "test".
    let run = if first == "run" { second } else { first };
    let run = run.split([':', '.']).next().unwrap_or_default();
    Some(match (program, first) {
        ("cd" | "echo" | "sleep" | "true" | "export" | "set", _) => return None,
        ("npm" | "pnpm" | "yarn" | "bun" | "deno", _) => match run {
            "test" | "t" | "tests" => For::Tests,
            "build" => For::Build,
            "install" | "i" | "ci" | "add" | "update" => For::Packages,
            _ if first == "run" => For::Script,
            _ => For::Other,
        },
        ("cargo", "test" | "nextest") | ("go" | "swift" | "dotnet" | "mvn" | "gradle" | "make", "test") => For::Tests,
        ("vitest" | "jest" | "mocha" | "pytest" | "rspec" | "ctest" | "phpunit", _) | ("playwright", "test") => {
            For::Tests
        }
        ("cargo" | "go" | "swift" | "dotnet" | "vite" | "docker" | "make", "build") | ("xcodebuild", _) => For::Build,
        ("pip" | "pip3" | "brew" | "apt" | "apt-get" | "gem" | "composer", "install")
        | ("cargo" | "uv" | "poetry", "add") => For::Packages,
        ("git", _) => For::Git,
        ("rg" | "grep" | "ag", _) => For::Search,
        ("node" | "python" | "python3" | "bash" | "sh" | "ruby", file)
            if [".js", ".mjs", ".cjs", ".ts", ".py", ".sh", ".rb"].iter().any(|it| file.ends_with(it)) =>
        {
            For::Script
        }
        _ => For::Other,
    })
}

/// These only show what they are given, less of it or in another order.
const SHOWS: [&str; 13] =
    ["head", "tail", "grep", "rg", "sed", "sort", "uniq", "wc", "cut", "tr", "cat", "less", "column"];

/// The command with nothing in quotes that parts it. Nothing: something else runs within it, or a quote never ends.
fn without_quotes(command: &str) -> Option<String> {
    let (mut quote, mut skips) = (None, false);
    let all = command.chars().map(|c| {
        if std::mem::take(&mut skips) {
            return '_';
        }
        match (quote, c) {
            (None | Some('"'), '\\') => skips = true,
            (None, '"' | '\'') => quote = Some(c),
            (Some(it), _) if it == c => quote = None,
            (Some(_), '|' | ';' | '&' | '\n') => return '_',
            _ => {}
        }
        c
    });
    let all: String = all.collect();
    let runs = ["$(", "`", "<(", ">("].iter().any(|it| command.contains(it));
    (quote.is_none() && !runs).then_some(all)
}

/// All parts of it are for the same, or nobody can say it in a word.
fn of(command: &str) -> For {
    let Some(command) = without_quotes(command) else { return For::Other };
    // What takes what came out can do anything with it, and what runs behind can be anything.
    let shows = |part: &str| {
        let mut words = part.split_whitespace();
        let program = words.next().unwrap_or_default();
        SHOWS.contains(&program)
            && !words.any(|it| program == "sed" && (it.starts_with("-i") || it.starts_with("--in")))
    };
    let one = |part: &str| {
        let mut all = part.split('|');
        let first = all.next().unwrap_or_default();
        let sure = all.all(shows) && !part.split_whitespace().any(|it| it.ends_with('&'));
        if sure { of_part(first) } else { Some(For::Other) }
    };
    let mut all =
        command.split("&&").flat_map(|it| it.split("||")).flat_map(|it| it.split([';', '\n'])).filter_map(one);
    let first = all.next().unwrap_or(For::Other);
    if all.all(|it| it == first) { first } else { For::Other }
}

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
fn now(item: &Item) -> Option<Now> {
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
                Tool::Run => match self::of(&call.target) {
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
    let wrong = if crate::story::failed(item) { came_wrong(item) } else { String::new() };
    Some(Now { id: item.id, sign, who, says, runs, wrong })
}

/// How it went wrong, in its own words where they are short.
fn came_wrong(item: &Item) -> String {
    let result = if let Body::Call(call) = &item.body { call.result.trim() } else { "" };
    let exit = Some(result).filter(|it| it.starts_with("exit ") && !it.contains('\n')).map(str::to_owned);
    counted(result, words::FAILED).or(exit).unwrap_or_else(|| words::FAILED.into())
}

/// A program that searches ends with 1 when there is nothing to find.
pub(crate) fn found_nothing(call: &Call) -> bool {
    call.tool == Tool::Run
        && call.result.trim() == "exit 1"
        && call.out.trim().is_empty()
        && of(&call.target) == For::Search
}

/// The newest of these in words that all differ, and the items that they stand for. The same once more moves its line to the
/// newest place.
pub(crate) fn newest(items: &[&Item]) -> (Vec<Now>, Vec<ItemId>) {
    let mut all: Vec<(Now, Vec<ItemId>)> = vec![];
    for item in items {
        let Some(mut it) = now(item) else { continue };
        let mut of = vec![];
        if let Some(at) = all.iter().position(|had| (&had.0.who, &had.0.says) == (&it.who, &it.says)) {
            let had = all.remove(at);
            (it.id, of) = (had.0.id, had.1);
        }
        of.push(item.id);
        all.push((it, of));
        // What went up is counted there, and never comes back down.
        if all.len() > LINES {
            all.remove(0);
        }
    }
    let (all, of): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    (all, of.concat())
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
    Did(What),
}

impl<'a> Counts<'a> {
    /// Nothing: what it did in its place says it.
    fn of(item: &'a Item) -> Option<Self> {
        Some(match &item.body {
            Body::Call(call) if call.is_in_nova() => return None,
            Body::Call(call) if call.is_refused() => Self::Refused,
            Body::Call(_) if looked(item).is_some() => Self::Looked,
            Body::Call(call) => match call.tool {
                Tool::Run => Self::Command(of(&call.target)),
                Tool::Search => Self::Command(For::Search),
                _ => Self::Tool(&call.tool),
            },
            Body::Did(did) => Self::Did(did.what),
            _ => return None,
        })
    }

    fn is(self, other: Self) -> bool {
        match (self, other) {
            (Self::Refused, Self::Refused) | (Self::Looked, Self::Looked) => true,
            (Self::Tool(a), Self::Tool(b)) => words::is_same(a, b),
            (Self::Command(a), Self::Command(b)) => a == b,
            (Self::Did(a), Self::Did(b)) => a == b,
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
            Self::Tool(Tool::Write) => 5,
            Self::Did(_) => 6,
            Self::Command(For::Search) => 7,
            Self::Tool(_) => 8,
            Self::Command(For::Packages) => 9,
            Self::Command(For::Git) => 10,
        })
    }

    fn says(self, all: &[&Item]) -> String {
        let n = all.len();
        match self {
            Self::Refused => format!("{} not allowed", words::many(n, "step", "steps")),
            Self::Looked => {
                let mut places: Vec<String> = vec![];
                for it in all.iter().filter_map(|i| looked(i)) {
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
            Self::Tool(_) | Self::Did(_) => {
                let says = words::activity(all.iter().copied(), false);
                let first = says.chars().next().map_or(0, char::len_utf8);
                // "ChatGPT" and the like stand behind their verb, so the first word is always one.
                says[..first].to_lowercase() + &says[first..]
            }
        }
    }
}

/// Where it only looked, by the name of that place.
fn looked(item: &Item) -> Option<String> {
    let Body::Call(Call { tool: Tool::Other(name), .. }) = &item.body else { return None };
    used::service(name).filter(|it| it.2.looks()).map(|it| it.1)
}

/// In words what these were, and at the right edge what came of them.
pub(crate) fn quiet(items: &[&Item], wrong: bool) -> (String, String) {
    let calls = || items.iter().filter_map(|i| if let Body::Call(call) = &i.body { Some(call) } else { None });
    let figure = calls().rev().filter(|it| wrong || it.state == CallState::Done).find_map(|it| {
        let tests = |what| counted(&it.result, what);
        let bad = || tests(words::FAILED).filter(|it| !it.starts_with("0 "));
        if wrong {
            let plain = Some(&it.result).filter(|it| it.starts_with("exit "));
            tests(words::FAILED).or_else(|| Some(plain.map_or(words::FAILED, |it| it.as_str()).to_owned()))
        } else {
            // "46 passed" of "46 passed, 2 failed" would say that all is well.
            bad().or_else(|| tests("passed"))
        }
    });
    let figure = figure.unwrap_or_default();
    // One that says what it is for says it best.
    if let [one] = items
        && let Some(why) = calls().next().and_then(|_| crate::story::why(one))
    {
        return (why.to_owned(), figure);
    }
    let mut parts: Vec<(Counts, Vec<&Item>)> = vec![];
    for item in items.iter().copied() {
        let Some(is) = Counts::of(item) else { continue };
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
    let says = parts.iter().map(|it| it.0.says(&it.1)).collect::<Vec<_>>().join(", ");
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
            let (lines, of) = newest(&items);
            let says: std::collections::HashSet<_> = lines.iter().map(|it| &it.says).collect();
            assert!(says.len() == lines.len() && lines.len() <= LINES, "{lines:?}");
            assert_eq!(
                lines.last().map(|it| it.says.clone()),
                now(items[n - 1]).map(|it| it.says),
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
