//! What a turn on code can prove, read from what really ran: which files are code, what a command measured before and after the
//! change, and whether something changed after it. No word of an agent is read here.

use crate::{Body, Call, CallState, Ended, Item, Ms, Tool};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// So many numbers at most, the largest change first.
pub const MOST: usize = 4;
/// The clock of the files and that of the engine are not quite the same one.
pub const CLOCKS: Ms = 100;

/// A number that the same command printed before the first change and after the last one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    /// The command as its agent wrote it.
    pub command: String,
    /// The words around the number: "Print a week". Empty where there are none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Both as they were printed, without their unit.
    pub before: String,
    pub after: String,
    pub unit: String,
    /// The places of both runs in the talk.
    pub runs: [u64; 2],
}

impl Measured {
    /// Both as numbers, to be drawn.
    pub fn values(&self) -> [f64; 2] {
        [&self.before, &self.after].map(|it| it.replace(',', "").parse().unwrap_or(0.0))
    }

    /// How many times as large the larger one is. Nothing is larger than what was nothing before.
    fn change(&self) -> f64 {
        let [a, b] = self.values();
        let (small, large) = (a.min(b), a.max(b));
        if small <= 0.0 { f64::INFINITY } else { large / small }
    }
}

/// The largest change first, and those that changed alike as they were printed.
pub fn largest(all: &mut Vec<Measured>) {
    all.sort_by(|a, b| b.change().total_cmp(&a.change()));
    all.truncate(MOST);
}

/// Whether this file is one of code: a change of it can break something that tests see. What one reads is none, and neither
/// are pictures and data.
pub fn is_code(path: &str) -> bool {
    const NAMES: [&str; 8] =
        ["dockerfile", "makefile", "gnumakefile", "rakefile", "gemfile", "justfile", "cmakelists.txt", "jenkinsfile"];
    const ENDS: [&str; 96] = [
        "rs", "go", "py", "pyi", "js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "vue", "svelte", "astro",
        "java", "kt", "kts", "scala", "groovy", "gradle", "c", "h", "cc", "cpp", "cxx", "hh", "hpp", "hxx", "inl", "m",
        "mm", "cs", "fs", "fsx", "vb", "swift", "dart", "php", "rb", "erb", "pl", "pm", "lua", "r", "jl", "ex", "exs",
        "erl", "hrl", "hs", "clj", "cljs", "cljc", "ml", "mli", "elm", "nim", "zig", "v", "sv", "vhd", "sol", "sh",
        "bash", "zsh", "fish", "ps1", "psm1", "bat", "cmd", "sql", "css", "scss", "sass", "less", "tf", "hcl", "proto",
        "graphql", "gql", "wgsl", "glsl", "hlsl", "vert", "frag", "metal", "asm", "s", "cmake", "nix", "awk", "tcl",
        "ipynb", "gd", "cu",
    ];
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    NAMES.contains(&&*name) || name.rsplit_once('.').is_some_and(|(_, end)| ENDS.contains(&end))
}

/// Whether this file is only for people to read, so that no test sees it: a `.md`, a text among the documents, the licence.
pub fn is_reading(path: &str) -> bool {
    let low = path.to_lowercase();
    let mut parts = low.rsplit(['/', '\\']);
    let name = parts.next().unwrap_or_default();
    name.ends_with(".md")
        || name.ends_with(".txt") && parts.any(|it| ["doc", "docs"].contains(&it))
        || ["license", "licence"].contains(&name.strip_suffix(".txt").unwrap_or(name))
}

/// "3 files": of a patch of several Codex says only how many they were.
pub fn is_several(call: &Call) -> bool {
    let many = |it: &str| !it.is_empty() && it.bytes().all(|b| b.is_ascii_digit());
    matches!(call.tool, Tool::Write | Tool::Read) && call.target.strip_suffix(" files").is_some_and(many)
}

/// What one patch did with several files: each path with the lines after it. Nothing where not all of them are there.
pub fn each_file(call: &Call) -> Option<Vec<(&str, Vec<&str>)>> {
    let many: usize = call.target.strip_suffix(" files").filter(|_| is_several(call))?.parse().ok()?;
    let mut all: Vec<(&str, Vec<&str>)> = vec![];
    if call.cut > 0 {
        return None;
    }
    for line in call.out.lines() {
        let says = line.strip_prefix("@@");
        let place = says.is_some_and(|it| {
            let line = it.trim().strip_prefix("Line ");
            it.trim().is_empty() || line.is_some_and(|it| it.bytes().all(|b| b.is_ascii_digit()))
        });
        match says {
            Some(" And more") => return None,
            Some(path) if !place => all.push((path.trim(), vec![])),
            _ if line == "…" => return None,
            _ => all.last_mut()?.1.push(line),
        }
    }
    (all.len() == many).then_some(all)
}

/// Whether this step changed a file that counts: one of code, or with `any` each one.
pub fn changes(item: &Item, any: bool) -> bool {
    let Body::Call(call) = &item.body else { return false };
    if call.tool != Tool::Write || call.state != CallState::Done {
        return false;
    }
    if any {
        return true;
    }
    match each_file(call) {
        Some(all) => all.iter().any(|it| is_code(it.0)),
        // Nobody says which they were.
        None => is_several(call) || is_code(&call.target),
    }
}

/// Whether each file counts that this turn changed, because none of them is code: `Cargo.toml`, a page, a table. Tests see
/// those too, and beside code they are only words about it.
pub fn any_counts<'a>(mut items: impl Iterator<Item = &'a Item>, ended: &Ended) -> bool {
    !ended.wrote.iter().any(|it| is_code(&it.path)) && !items.any(|i| changes(i, false))
}

/// Whether nothing that counts changed after this command began: no step after it, and no file since it ended, which is how
/// one sees what another command wrote.
pub fn is_last(run: &Item, last: Option<u64>, ended: &Ended) -> bool {
    let Body::Call(call) = &run.body else { return false };
    let end = run.at + call.took.unwrap_or(0);
    last.is_none_or(|last| last < run.n) && ended.changed_at.is_none_or(|at| at <= end + CLOCKS)
}

/// These test, build, install or look through the code, by the names of the programs and of what a project calls such a script.
const MAKES: [&str; 45] = [
    "build",
    "install",
    "compile",
    "compileall",
    "check",
    "clippy",
    "lint",
    "ci",
    "add",
    "e2e",
    "tsc",
    "webpack",
    "vite",
    "rollup",
    "esbuild",
    "gradle",
    "gradlew",
    "mvn",
    "mvnw",
    "ninja",
    "cmake",
    "ctest",
    "xcodebuild",
    "jest",
    "mocha",
    "playwright",
    "cypress",
    "phpunit",
    "tox",
    "nox",
    "nextest",
    "karma",
    "ava",
    "verify",
    "package",
    "assemble",
    "sync",
    "restore",
    "publish",
    "pack",
    "eslint",
    "prettier",
    "ruff",
    "mypy",
    "turbo",
];

/// Whether something in this command tests, builds or brings in packages. The times and the sizes that it prints are its own
/// then, and no number of the work.
pub fn makes(command: &str) -> bool {
    command.split([';', '|', '&', '(', ')', '\n']).any(|part| {
        // Without the folders in a path, for one of them can be called "build".
        let words = part.split_whitespace().take(6).filter(|it| !it.starts_with('-') && !it.contains('='));
        let words: Vec<_> = words.map(|it| it.rsplit(['/', '\\']).next().unwrap_or(it).to_lowercase()).collect();
        let begins = |all: &[&str]| {
            let pieces = |it: &String| {
                it.split(|c: char| !c.is_alphanumeric()).any(|it| all.iter().any(|word| it.starts_with(word)))
            };
            words.iter().any(pieces)
        };
        let named = |it: &String| it.split(|c: char| !c.is_alphanumeric()).any(|it| MAKES.contains(&it));
        !begins(&["bench"])
            && (begins(&["test", "spec", "pytest", "vitest", "rspec", "unittest"])
                || part.contains("--test")
                || words.iter().any(named)
                || words.first().is_some_and(|it| it == "make"))
    })
}

/// What the same command measured before the first change of this turn and after its last one. `items`: all of the turn that
/// `ended` ends, in any order.
pub fn measured<'a>(items: impl Iterator<Item = &'a Item>, ended: &Ended) -> Vec<Measured> {
    let mut items: Vec<_> = items.filter(|i| matches!(i.body, Body::Call(_))).collect();
    items.sort_unstable_by_key(|i| i.n);
    let any = any_counts(items.iter().copied(), ended);
    let changed: Vec<_> = items.iter().filter(|i| changes(i, any)).map(|i| i.n).collect();
    let ran = |i: &&Item| matches!(&i.body, Body::Call(it) if it.tool == Tool::Run && it.state != CallState::Refused);
    let runs: Vec<_> = items.into_iter().filter(ran).collect();
    let by_command = ended.wrote.iter().any(|it| any || is_code(&it.path));
    let first = match (changed.first(), by_command) {
        (None, false) => return vec![],
        // Any command from the first one on can have written it.
        (_, true) => runs.first().map(|i| i.n + 1).into_iter().chain(changed.first().copied()).min().unwrap_or(0),
        (Some(first), false) => *first,
    };
    // By what ran and where, the last run before the change and the last one after it.
    let mut before: HashMap<(&str, &str), &Item> = HashMap::new();
    let mut after = before.clone();
    for run in runs {
        let Body::Call(call) = &run.body else { continue };
        let key = (call.target.trim(), &*call.at);
        // What came of it, or what it printed, can say that it ran tests, whatever it is called.
        let tested = call.result == crate::NO_TESTS || counts(call);
        if call.state != CallState::Done || call.behind || key.0.is_empty() || tested || makes(key.0) {
            continue;
        }
        if run.n < first {
            before.insert(key, run);
        } else if is_last(run, changed.last().copied(), ended) {
            after.insert(key, run);
        }
    }
    let mut pairs: Vec<_> = after.into_iter().filter_map(|(key, now)| Some((*before.get(&key)?, now))).collect();
    pairs.sort_unstable_by_key(|it| it.0.n);
    let mut all: Vec<_> = pairs.into_iter().flat_map(|(was, now)| differ(was, now)).collect();
    largest(&mut all);
    all
}

/// The numbers of which this can be said, for ends that were kept before there were any: of each turn that is here as a whole.
/// `items`: the newest first.
pub fn fill(items: &mut [Item]) {
    let ends: Vec<_> = (0..items.len()).filter(|at| matches!(items[*at].body, Body::Ended(_))).collect();
    for (nth, at) in ends.iter().copied().enumerate() {
        // Before the last of them the turn can begin with something that is not here.
        let to = match ends.get(nth + 1) {
            Some(to) => *to,
            None if items.last().is_some_and(|i| i.n <= 1) => items.len(),
            None => continue,
        };
        let Body::Ended(ended) = &items[at].body else { continue };
        if !ended.numbers.is_empty() {
            continue;
        }
        let all = measured(items[at + 1..to].iter(), ended);
        if let Body::Ended(ended) = &mut items[at].body {
            ended.numbers = all;
        }
    }
}

/// A number with its unit in a line, and where it stands there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Number<'a> {
    value: &'a str,
    unit: &'a str,
    from: usize,
    to: usize,
}

const UNITS: [&str; 34] = [
    "ns", "µs", "μs", "us", "ms", "s", "sec", "secs", "second", "seconds", "min", "minutes", "B", "kB", "KB", "KiB",
    "MB", "MiB", "GB", "GiB", "TB", "bytes", "byte", "%", "fps", "Hz", "kHz", "MHz", "GHz", "FPS", "tps", "rps", "qps",
    "x",
];

/// The unit that these words begin with, and how long it is there: "ms", "MB/s", "requests/sec", "ops per second".
fn unit_of(rest: &str) -> Option<&str> {
    let word = |it: &str| it.find(|c: char| !(c.is_alphabetic() || c == '%')).unwrap_or(it.len());
    let first = word(rest);
    if first == 0 {
        return None;
    }
    let is_time = |it: &str| ["s", "sec", "second"].contains(&it);
    let whole = |end: usize| {
        let more = rest[end..].chars().next();
        // "3 ms-old" says something else than its beginning.
        more.is_none_or(|c| !c.is_alphanumeric() && !matches!(c, '/' | '-' | '_' | '%'))
    };
    if let Some(per) = rest[first..].strip_prefix('/') {
        // "requests/s", and "ns/iter" of what has a unit already.
        let (end, known) = (first + 1 + word(per), UNITS.contains(&&rest[..first]) && word(per) > 0);
        return ((known || is_time(&per[..word(per)])) && whole(end)).then(|| &rest[..end]);
    }
    if let Some(per) = rest[first..].strip_prefix(" per ") {
        let end = first + 5 + word(per);
        return (is_time(&per[..word(per)]) && whole(end)).then(|| &rest[..end]);
    }
    (UNITS.contains(&&rest[..first]) && whole(first)).then(|| &rest[..first])
}

/// All numbers of a line that have a unit. Not one of a version, a date, a time of day or an address, and no part of a longer
/// time: of "1 m 12 s" the seconds are not how long it took.
fn numbers(line: &str) -> Vec<Number<'_>> {
    let mut all = vec![];
    let mut at = 0;
    while let Some(from) = line[at..].find(|c: char| c.is_ascii_digit()).map(|it| at + it) {
        let end = line[from..]
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
            .map_or(line.len(), |it| from + it);
        at = end;
        let value = &line[from..end];
        let before = line[..from].chars().next_back();
        let alone = before.is_none_or(|c| {
            !c.is_alphanumeric() && !matches!(c, '.' | ',' | '-' | '_' | '/' | ':' | '#' | '+' | '±' | '~' | '\\' | '@')
        });
        if !alone || !is_number(value) || goes_on(&line[..from]) {
            continue;
        }
        let gap = usize::from(line[end..].starts_with(' '));
        if let Some(unit) = unit_of(&line[end + gap..]) {
            all.push(Number { value, unit, from, to: end + gap + unit.len() });
        }
    }
    all
}

/// "612", "0.04" and "1,204.5". Not "1.2.3", "3,2" or "7.".
fn is_number(it: &str) -> bool {
    let (whole, part) = it.split_once('.').map_or((it, None), |(a, b)| (a, Some(b)));
    let digits = |it: &str| !it.is_empty() && it.bytes().all(|b| b.is_ascii_digit());
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or("");
    let grouped = !whole.contains(',') || first.len() <= 3;
    part.is_none_or(digits) && digits(first) && grouped && groups.all(|it| it.len() == 3 && digits(it))
}

/// These words end with the larger part of a time: "1 m ", "2 hours ".
fn goes_on(before: &str) -> bool {
    let words = before.trim_end();
    let unit = words.len() - words.chars().rev().take_while(|c| c.is_alphabetic()).map(char::len_utf8).sum::<usize>();
    let long = ["d", "h", "hr", "hrs", "hour", "hours", "m", "min", "mins", "minute", "minutes", "s", "sec"];
    long.contains(&&words[unit..]) && words[..unit].trim_end().ends_with(|c: char| c.is_ascii_digit())
}

/// How long a tool says that it took itself, as Cargo and those that run tests do. That is no number of the work.
fn is_own_clock(line: &str, tests: bool) -> bool {
    let line = line.trim_start_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let begins = |all: &[&str]| all.iter().any(|it| line.starts_with(it));
    begins(&["finished ", "done in ", "built in ", "compiled "])
        || tests && begins(&["time", "duration", "test result:", "summary", "ran ", "tests ", "start at", "ok "])
        || tests && [" passed", " failed"].iter().any(|it| line.contains(it))
}

/// The words around a number, without what only led to it.
fn named(line: &str, it: &Number) -> String {
    let trim = |it: &str| {
        it.trim_matches(|c: char| {
            c.is_whitespace()
                || matches!(c, ':' | '=' | '|' | '-' | '.' | ',' | '(' | ')' | '[' | ']' | '>' | '*' | '…')
        })
        .to_owned()
    };
    let words = [trim(&line[..it.from]), trim(&line[it.to..])];
    crate::clip(&words.into_iter().find(|it| !it.is_empty()).unwrap_or_default(), 60)
}

/// A number of a line, and all of that line but the number itself.
struct Said {
    around: String,
    value: String,
    unit: String,
    name: String,
}

/// A script can have started tests, and then only its output says so.
fn counts(call: &Call) -> bool {
    [&call.result, &call.out].iter().any(|it| crate::counts_tests(it))
}

/// The lines of both that are the same but for one number with its unit. A line that stands there twice says nothing of which is
/// which.
fn differ(was: &Item, now: &Item) -> Vec<Measured> {
    let (Body::Call(a), Body::Call(b)) = (&was.body, &now.body) else { return vec![] };
    let read = |call: &Call| {
        let tests = counts(call);
        let mut all: Vec<Said> = vec![];
        for line in call.out.lines().filter(|it| !is_own_clock(it, tests)) {
            // Tables have as much air before a number as it leaves.
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            for it in numbers(&line) {
                let around = [&line[..it.from], &line[it.from + it.value.len()..]].join("\u{0}");
                all.push(Said { around, value: it.value.into(), unit: it.unit.into(), name: named(&line, &it) });
            }
        }
        all
    };
    let command = b.target.trim();
    let (a, b) = (read(a), read(b));
    let once = |all: &[Said], it: &Said| all.iter().filter(|one| one.around == it.around).count() == 1;
    let mut all = vec![];
    for it in a.iter().filter(|it| once(&a, it) && once(&b, it)) {
        let Some(new) = b.iter().find(|new| new.around == it.around && new.value != it.value) else { continue };
        all.push(Measured {
            command: command.into(),
            name: it.name.clone(),
            before: it.value.clone(),
            after: new.value.clone(),
            unit: it.unit.clone(),
            runs: [was.n, now.n],
        });
    }
    largest(&mut all);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Changes, ItemId, ThingId, Wrote};

    fn step(n: u64, call: Call) -> Item {
        let (id, thing) = (ItemId(uuid::Uuid::from_u128(n.into())), ThingId(uuid::Uuid::nil()));
        Item { id, thing, n, rev: n, at: n as Ms * 1_000, run: None, stands: None, body: Body::Call(call) }
    }

    fn ran(n: u64, target: &str, out: &str) -> Item {
        let (target, out) = (target.into(), out.into());
        step(n, Call { tool: Tool::Run, target, out, state: CallState::Done, took: Some(400), ..Call::default() })
    }

    fn wrote(n: u64, target: &str) -> Item {
        let changes = Some(Changes { files: 1, added: 1, removed: 0 });
        step(n, Call { tool: Tool::Write, target: target.into(), changes, state: CallState::Done, ..Call::default() })
    }

    /// "Print a week 612 to 214 ms", of all that was measured.
    fn says(items: &[Item], ended: &Ended) -> Vec<String> {
        let all = measured(items.iter(), ended);
        all.iter()
            .map(|it| format!("{} {} to {} {}", it.name, it.before, it.after, it.unit).trim().to_owned())
            .collect()
    }

    /// The same command before and after a change, with these two outputs.
    fn of(before: &str, after: &str) -> Vec<String> {
        says(&[ran(1, "npm run bench", before), wrote(2, "pay.ts"), ran(3, "npm run bench", after)], &Ended::default())
    }

    #[test]
    fn a_line_that_is_the_same_but_for_one_number_is_measured() {
        for (before, after, says) in [
            ("Print a week: 612 ms", "Print a week: 214 ms", "Print a week 612 to 214 ms"),
            ("Memory:   9 MB", "Memory: 146 MB", "Memory 9 to 146 MB"),
            ("coverage 81.5%", "coverage 84%", "coverage 81.5 to 84 %"),
            ("1,204 requests/sec", "998 requests/sec", "1,204 to 998 requests/sec"),
            ("till  12 orders per second", "till  40 orders per second", "till 12 to 40 orders per second"),
            ("week of 7 days = 3.2s", "week of 7 days = 1.1s", "week of 7 days 3.2 to 1.1 s"),
            ("total   612 ns/iter", "total   600 ns/iter", "total 612 to 600 ns/iter"),
            ("90 MB/s", "120 MB/s", "90 to 120 MB/s"),
        ] {
            assert_eq!(of(before, after), [says], "{before}");
        }
    }

    #[test]
    fn what_only_looks_like_a_number_is_none() {
        for (before, after) in [
            // No unit, or a word that is none.
            ("48 lines", "52 lines"),
            ("port 8080", "port 8081"),
            ("3 server", "4 server"),
            ("5 minus", "6 minus"),
            // A version, a time of day, an address, a name, a date.
            ("node v1.2.3 ms", "node v1.2.4 ms"),
            ("at 12:45:10 s", "at 12:45:11 s"),
            ("run-12 ms", "run-13 ms"),
            ("a7f12 ms", "a7f13 ms"),
            ("out/12 s", "out/13 s"),
            ("2026-12-30 s", "2026-12-31 s"),
            ("3,2 s", "3,4 s"),
            ("1.2.3 MB", "1.2.4 MB"),
            // A part of a longer time says something else than the time.
            ("took 1 m 12 s", "took 1 m 30 s"),
            ("took 1m12s", "took 1m30s"),
            // How far it spreads is not what it is.
            ("+12 ms", "+13 ms"),
            // More than one is another.
            ("612 ms of 700 ms", "214 ms of 300 ms"),
            ("7 days 612 ms", "8 days 214 ms"),
            // Another unit, or other words.
            ("612 ms", "1 s"),
            ("Print a week: 612 ms", "Print a year: 214 ms"),
            // The same.
            ("612 ms", "612 ms"),
            // Nobody knows which is which.
            ("step 5 ms\nstep 9 ms", "step 6 ms\nstep 8 ms"),
        ] {
            assert_eq!(of(before, after), [""; 0], "{before}");
        }
    }

    /// How long Cargo built, or those that run the tests took for that, is not what the work is about.
    #[test]
    fn the_clock_of_a_tool_is_no_number_of_the_work() {
        let built =
            |s: &str, week: u8| format!("    Finished `release` profile [optimized] target(s) in {s}s\nweek {week} ms");
        assert_eq!(of(&built("41.20", 6), &built("0.31", 5)), ["week 6 to 5 ms"]);
        let tests = |s: &str| format!("ok 1\nTests:       48 passed, 48 total\nTime:        {s} s");
        let run = |n, s| {
            let mut it = ran(n, "npm test", &tests(s));
            if let Body::Call(call) = &mut it.body {
                call.result = "48 passed".into();
            }
            it
        };
        assert_eq!(says(&[run(1, "3.2"), wrote(2, "pay.ts"), run(3, "1.1")], &Ended::default()), [""; 0]);
        // A script started them, so its result is no number of tests.
        let all = |s: &str| format!("==== 12 passed in {s}s ====");
        assert_eq!(of(&all("1.23"), &all("1.10")), [""; 0]);
        assert_eq!(
            of("Time: 3.2 s", "Time: 1.1 s"),
            ["Time 3.2 to 1.1 s"],
            "of a program that runs no tests it is one"
        );
    }

    /// The times of its files and of its steps are those of the program, however it writes them.
    #[test]
    fn what_tests_builds_or_installs_measures_nothing_of_the_work() {
        let of = |command: &str, before: &str, after: &str| {
            says(&[ran(1, command, before), wrote(2, "pay.ts"), ran(3, command, after)], &Ended::default())
        };
        for (command, line) in [
            ("npx vitest run", " ✓ src/till.test.ts (4 tests) # ms"),
            ("npm test", "PASS src/till.test.ts (# ms)"),
            ("go test ./...", "ok  \tshop/till\t#s"),
            ("npm run test:e2e", "till # ms"),
            ("uv run pytest --durations=3", "#s call tests/till.py::test_week"),
            ("cd web && npm run build", "dist/till.js # kB"),
            ("npm ci", "added 9 packages in # s"),
            ("./gradlew build", "till # ms"),
            ("cargo build --timings", "till # s"),
            ("npm run bench && npm test", "till # ms"),
        ] {
            let line = |n: &str| line.replace('#', n);
            assert_eq!(of(command, &line("12"), &line("15")), [""; 0], "{command}");
        }
        // What came of it says that it ran tests, whatever its name is.
        let run = |n, ms: u32| {
            let mut it = ran(n, "./all.sh", &format!("till {ms} ms"));
            if let Body::Call(call) = &mut it.body {
                call.result = "48 passed".into();
            }
            it
        };
        assert_eq!(says(&[run(1, 12), wrote(2, "pay.ts"), run(3, 15)], &Ended::default()), [""; 0]);
        for command in ["npm run bench", "cargo bench", "python3 week.py", "go run ./cmd/week", "make bench"] {
            assert_eq!(of(command, "week 12 ms", "week 15 ms"), ["week 12 to 15 ms"], "{command}");
        }
    }

    #[test]
    fn the_four_largest_changes_come_first() {
        let lines = |all: [u32; 6]| {
            ["a", "b", "c", "d", "e", "f"]
                .iter()
                .zip(all)
                .map(|(name, it)| format!("{name}: {it} ms\n"))
                .collect::<String>()
        };
        let all = of(&lines([10, 10, 10, 10, 10, 10]), &lines([11, 40, 10, 5, 13, 12]));
        assert_eq!(all, ["b 10 to 40 ms", "d 10 to 5 ms", "e 10 to 13 ms", "f 10 to 12 ms"]);
    }

    #[test]
    fn only_a_run_before_the_first_change_and_one_after_the_last_count() {
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let none = Ended::default();
        assert_eq!(
            says(&[bench(1, 9), wrote(2, "a.ts"), bench(3, 5), wrote(4, "b.ts")], &none),
            [""; 0],
            "before the last"
        );
        assert_eq!(
            says(&[wrote(1, "a.ts"), bench(2, 9), wrote(3, "b.ts"), bench(4, 5)], &none),
            [""; 0],
            "after the first"
        );
        assert_eq!(says(&[bench(1, 9), bench(2, 5)], &none), [""; 0], "nothing changed");
        assert_eq!(says(&[wrote(1, "a.ts"), bench(2, 5)], &none), [""; 0], "it ran once");
        let all = [bench(1, 9), wrote(2, "a.ts"), bench(3, 7), bench(4, 5), wrote(5, "notes.md")];
        assert_eq!(says(&all, &none), ["week 9 to 5 ms"], "a file that is no code changes nothing in it");
        // Another folder is another command, and one that was cut off says nothing.
        let mut other = [bench(1, 9), wrote(2, "a.ts"), bench(3, 5)];
        if let Body::Call(call) = &mut other[2].body {
            call.at = "/shop".into();
        }
        assert_eq!(says(&other, &none), [""; 0]);
        for state in [CallState::CutOff, CallState::Failed, CallState::Running, CallState::Refused] {
            let mut all = [bench(1, 9), wrote(2, "a.ts"), bench(3, 5)];
            if let Body::Call(call) = &mut all[2].body {
                call.state = state;
            }
            assert_eq!(says(&all, &none), [""; 0], "{state:?}");
        }
    }

    /// No step says when a command wrote a file. Its folder knows when that was the last time, and nobody knows the first.
    #[test]
    fn what_a_command_wrote_counts_as_a_change_too() {
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let by = |at| Ended {
            wrote: vec![Wrote { path: "a.ts".into(), added: 1, removed: 0, new: false }],
            changed_at: at,
            ..Ended::default()
        };
        let all = [bench(1, 9), ran(2, "sed -i s/a/b/ a.ts", ""), bench(3, 5)];
        assert_eq!(says(&all, &by(Some(2_300))), ["week 9 to 5 ms"]);
        assert_eq!(says(&all, &by(Some(4_000))), [""; 0], "it changed once more since");
        let late = [ran(1, "sed -i s/a/b/ a.ts", ""), bench(2, 9), bench(3, 5)];
        assert_eq!(says(&late, &by(Some(2_600))), [""; 0], "the first run can have been after the change");
    }

    /// `Cargo.toml`, a page, a table: who changes only such files and measures twice wants to see what it did.
    #[test]
    fn in_a_turn_that_changed_no_code_each_file_counts() {
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let none = Ended::default();
        assert_eq!(says(&[bench(1, 9), wrote(2, "Cargo.toml"), bench(3, 5)], &none), ["week 9 to 5 ms"]);
        let later = [bench(1, 9), wrote(2, "Cargo.toml"), bench(3, 5), wrote(4, "page.html")];
        assert_eq!(says(&later, &none), [""; 0], "before the last");
        let by = Ended {
            wrote: vec![Wrote { path: "page.html".into(), added: 1, removed: 0, new: false }],
            ..Ended::default()
        };
        let all = [bench(1, 9), ran(2, "npm run pages", ""), bench(3, 5)];
        assert_eq!(says(&all, &Ended { changed_at: Some(2_300), ..by.clone() }), ["week 9 to 5 ms"]);
        assert_eq!(says(&all, &Ended { changed_at: Some(4_000), ..by }), [""; 0], "it changed once more since");
    }

    #[test]
    fn an_end_from_before_gets_its_numbers_when_its_turn_is_here() {
        let end = |n| Item { body: Body::Ended(Ended::default()), ..step(n, Call::default()) };
        let bench = |n, ms: u32| ran(n, "npm run bench", &format!("week {ms} ms"));
        let turn = |n| [bench(n, 9), wrote(n + 1, "a.ts"), bench(n + 2, 5), end(n + 3)];
        let numbers = |all: &[Item]| {
            let of = |i: &Item| if let Body::Ended(it) = &i.body { Some(it.numbers.len()) } else { None };
            all.iter().filter_map(of).collect::<Vec<_>>()
        };
        let mut all: Vec<_> = turn(1).into_iter().chain(turn(5)).rev().collect();
        fill(&mut all);
        assert_eq!(numbers(&all), [1, 1]);
        let mut some: Vec<_> = turn(5).into_iter().chain(turn(9)).rev().collect();
        fill(&mut some);
        assert_eq!(numbers(&some), [1, 0], "of the last one nobody knows what stood before");
    }

    #[test]
    fn code_is_what_tests_can_see() {
        for path in ["src/pay.rs", "C:\\shop\\Till.TSX", "Makefile", "web/shop.css", "build.gradle", "a/Dockerfile"] {
            assert!(is_code(path), "{path}");
        }
        for path in
            ["README.md", "shop.png", "prices.csv", "report.html", "notes.txt", "LICENSE", "rs", "a.rs/notes", ""]
        {
            assert!(!is_code(path), "{path}");
        }
    }

    #[test]
    fn a_patch_of_several_files_is_read_file_by_file() {
        let patch = |target: &str, out: &str| Call {
            tool: Tool::Write,
            target: target.into(),
            out: out.into(),
            state: CallState::Done,
            ..Call::default()
        };
        let two = "@@ src/a.ts\n@@ Line 4\n-old\n+new\n@@ notes.md\n+one";
        let both = patch("2 files", two);
        assert_eq!(
            each_file(&both).unwrap(),
            [("src/a.ts", vec!["@@ Line 4", "-old", "+new"]), ("notes.md", vec!["+one"])]
        );
        assert!(each_file(&patch("3 files", two)).is_none(), "one is missing");
        assert!(each_file(&patch("2 files", &format!("{two}\n@@ And more"))).is_none());
        assert!(each_file(&patch("src/a.ts", two)).is_none());
        assert!(changes(&step(1, patch("2 files", two)), false));
        assert!(!changes(&step(1, patch("2 files", "@@ a.md\n+one\n@@ b.md\n+one")), false));
        // It stays whole on its way, for only here stands which they were.
        let mut item = step(1, patch("2 files", &format!("{two}{}", "\n+more".repeat(60))));
        item.cut();
        assert!(matches!(&item.body, Body::Call(it) if it.cut == 0 && each_file(it).is_some()));
    }
}
