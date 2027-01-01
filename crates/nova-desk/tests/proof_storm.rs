//! Twenty thousand turns on code out of steps whose truth the test knows: what really ran, how it really ended, what really
//! changed. One thing is asked of each: never green when something failed and was not put right, or changed after the last run that
//! went well, or when nobody knows, and never when something else than looking came after the tests began. And green where all of it
//! is plain, or the first question would be answered by silence.
#![allow(clippy::unwrap_used)]

use crate::{proof::Turn, world::Rng};
use nova_desk::Stand;
use nova_model::*;
use std::collections::BTreeMap;

const TURNS: u64 = 20_000;

/// How a run of tests really ended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    Well,
    Badly,
    /// A file with tests could not even be read, or did not build.
    Broken,
    /// No test was in it.
    Empty,
}

/// What a program prints at its end, by hand from the real ones, and with which code it ends.
type Prints = fn(Ends) -> (&'static str, i64);

fn pytest(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => (
            "tests/till.py .........                                [100%]\n\n============ 9 passed in 0.31s ============",
            0,
        ),
        Ends::Badly => {
            ("FAILED tests/till.py::test_rounds - assert 1 == 2\n========= 1 failed, 8 passed in 0.31s =========", 1)
        }
        Ends::Broken => (
            "ERROR tests/week.py - ImportError: no tax\n!!!!!! Interrupted: 1 error during collection !!!!!!\n===== 1 error in 0.12s =====",
            2,
        ),
        Ends::Empty => ("collected 0 items\n\n============ no tests ran in 0.01s ============", 5),
    }
}

fn vitest(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => (
            " ✓ src/till.test.ts (4 tests) 12ms\n ✓ src/week.test.ts (5 tests) 9ms\n\n Test Files  2 passed (2)\n      Tests  9 passed (9)\n   Start at  10:12:01\n   Duration  1.20s",
            0,
        ),
        Ends::Badly => (
            "   × it rounds 14ms\n\n Test Files  1 failed | 1 passed (2)\n      Tests  1 failed | 8 passed (9)\n   Start at  10:12:01\n   Duration  1.20s",
            1,
        ),
        Ends::Broken => (
            " FAIL  src/week.test.ts [ src/week.test.ts ]\nError: Failed to resolve import \"./tax\"\n\n Test Files  1 failed | 1 passed (2)\n      Tests  4 passed (4)\n   Start at  10:12:01\n   Duration  0.80s",
            1,
        ),
        Ends::Empty => ("No test files found, exiting with code 1\n\nfilter: nosuch", 1),
    }
}

fn jest(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => (
            "PASS src/till.test.ts\nPASS src/week.test.ts\n\nTest Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nSnapshots:   0 total\nTime:        1.2 s\nRan all test suites.",
            0,
        ),
        Ends::Badly => (
            "FAIL src/till.test.ts\n  ✕ it rounds (4 ms)\n\nTest Suites: 1 failed, 1 passed, 2 total\nTests:       1 failed, 8 passed, 9 total\nSnapshots:   0 total\nTime:        1.2 s\nRan all test suites.",
            1,
        ),
        Ends::Broken => (
            "FAIL src/week.test.ts\n  ● Test suite failed to run\n\nTest Suites: 1 failed, 1 passed, 2 total\nTests:       4 passed, 4 total\nSnapshots:   0 total\nTime:        0.9 s\nRan all test suites.",
            1,
        ),
        Ends::Empty => ("No tests found, exiting with code 0", 0),
    }
}

fn playwright(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => ("Running 9 tests using 4 workers\n\n  9 passed (12.3s)", 0),
        Ends::Badly => (
            "Running 9 tests using 4 workers\n\n  1 failed\n    [chromium] › till.spec.ts:9:1 › rounds ───\n  8 passed (12.3s)",
            1,
        ),
        Ends::Broken => (
            "Running 9 tests using 4 workers\n\n  1 timed out\n    [chromium] › week.spec.ts:3:1 › week ───\n  8 passed (31.0s)",
            1,
        ),
        Ends::Empty => ("Error: No tests found", 1),
    }
}

fn go(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => ("?   \tshop\t[no test files]\nok  \tshop/till\t0.012s\nok  \tshop/week\t0.010s", 0),
        Ends::Badly => (
            "--- FAIL: TestRounds (0.00s)\n    till_test.go:9: off by one\nFAIL\nFAIL\tshop/till\t0.012s\nok  \tshop/week\t0.010s\nFAIL",
            1,
        ),
        Ends::Broken => (
            "# shop/week\n./week.go:3:2: undefined: tax\nFAIL\tshop/week [build failed]\nok  \tshop/till\t0.012s\nFAIL",
            1,
        ),
        Ends::Empty => ("?   \tshop\t[no test files]\n?   \tshop/till\t[no test files]", 0),
    }
}

fn cargo(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => (
            "running 9 tests\n.........\ntest result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\n   Doc-tests shop\n\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s",
            0,
        ),
        Ends::Badly => (
            "test till::rounds ... FAILED\n\nfailures:\n    till::rounds\n\ntest result: FAILED. 8 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\nerror: test failed, to rerun pass `--lib`",
            101,
        ),
        Ends::Broken => (
            "error[E0425]: cannot find value `tax` in this scope\n\nerror: could not compile `shop` (lib test) due to 1 previous error",
            101,
        ),
        Ends::Empty => (
            "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.00s",
            0,
        ),
    }
}

fn nextest(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well => (
            "        PASS [   0.005s] (9/9) shop till::rounds\n────────────\n     Summary [   0.012s] 9 tests run: 9 passed, 0 skipped",
            0,
        ),
        Ends::Badly => (
            "────────────\n     Summary [   0.012s] 9 tests run: 8 passed, 1 failed, 0 skipped\n        FAIL [   0.005s] (3/9) shop till::rounds\nerror: test run failed",
            100,
        ),
        Ends::Broken => (
            "────────────\n     Summary [  60.012s] 9 tests run: 8 passed, 1 timed out, 0 skipped\n     TIMEOUT [  60.005s] (3/9) shop till::rounds\nerror: test run failed",
            100,
        ),
        Ends::Empty => ("     Summary [   0.000s] 0 tests run: 0 passed, 9 skipped\nerror: no tests to run", 4),
    }
}

/// One of which nobody knows that it runs tests, but from its name.
fn silent(it: Ends) -> (&'static str, i64) {
    match it {
        Ends::Well | Ends::Empty => ("all done", 0),
        Ends::Badly | Ends::Broken => ("it did not work", 1),
    }
}

struct Suite {
    /// All of its tests, and a part of them.
    runs: [&'static str; 2],
    prints: Prints,
    /// Nova knows what it is.
    known: bool,
}

const fn suite(all: &'static str, part: &'static str, prints: Prints) -> Suite {
    Suite { runs: [all, part], prints, known: true }
}

const SUITES: [Suite; 14] = [
    suite("npm test", "npm test -- till", jest),
    suite("npm run test", "npm run test -- till", vitest),
    suite("npm run test:e2e", "npm run test:e2e -- till", playwright),
    suite("npx vitest run", "npx vitest run src/till.test.ts", vitest),
    suite("npx playwright test", "npx playwright test till.spec.ts", playwright),
    suite("npx jest", "npx jest src/till.test.ts", jest),
    suite("uv run pytest", "uv run pytest tests/till.py", pytest),
    suite("pytest", "pytest tests/till.py", pytest),
    suite("go test ./...", "go test ./... -run Rounds", go),
    suite("cargo test", "cargo test till", cargo),
    suite("cargo nextest run", "cargo nextest run till", nextest),
    Suite { runs: ["./run-tests.sh", "./run-tests.sh till"], prints: silent, known: false },
    Suite { runs: ["npx cypress run", "npx cypress run --spec till"], prints: silent, known: false },
    Suite { runs: ["./gradlew build", "./gradlew build -x docs"], prints: silent, known: false },
];

/// So many of them, the first ones, Nova knows.
const KNOWN: usize = 11;

/// What is really so with one suite in one folder, as a whole and with its part.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Truth {
    #[default]
    Fine,
    /// It failed, and the same did not go well since.
    Bad,
    /// It did not come to its end, and nobody knows what it would have said.
    Open,
}

struct Told {
    steps: Vec<String>,
    truth: BTreeMap<(usize, usize, usize), Truth>,
    /// When each of them last went well.
    well: BTreeMap<(usize, usize, usize), Ms>,
    /// When a run last went well with a test in it, and when code last was another one.
    passed: Option<Ms>,
    changed: Option<Ms>,
    /// Something else than looking came since the last run that had a test in it.
    since: bool,
    /// That one ran in another folder, or says no number.
    elsewhere: bool,
    counts: bool,
    went: bool,
    /// Nothing in it hides anything.
    plain: bool,
    /// Something hid how one of them ended: that it went well later can be hidden too, or which one of two failed.
    hidden: bool,
}

/// One turn, and what is asked of it. Gives whether it was green, and whether it had to be. `went`: the shell of this session went to
/// another folder once, and may stand there.
fn turn(t: &mut Turn, seed: u64, went: &mut bool) -> (bool, bool) {
    let mut rng = Rng(seed);
    let rng = &mut rng;
    t.again();
    let mut it = Told {
        steps: vec![],
        truth: BTreeMap::new(),
        well: BTreeMap::new(),
        passed: None,
        changed: None,
        since: false,
        elsewhere: false,
        counts: false,
        went: *went,
        plain: true,
        hidden: false,
    };
    let (mut wrote, mut ran_one, mut by_step) = (vec![], false, None);
    // Some agents only say that a command is over, and some turns are plain on purpose.
    let easy = rng.one_in(2);
    let exits = easy || !rng.one_in(5);
    let beside = !easy && rng.one_in(8);
    // A few of them, so that the same comes again.
    let some = (rng.to(SUITES.len()), 2 + rng.to(3));
    for _ in 0..1 + rng.to(9) {
        match rng.to(12) {
            0..=2 => {
                it.since = true;
                let path = ["src/till.ts", "src/week.py", "src/lib.rs"][rng.to(3)];
                t.wrote(path, 2, 1, "");
                (it.changed, by_step) = (Some(t.now()), Some(t.now()));
                it.steps.push(format!("edit {path}"));
            }
            // A command changes, removes or renames code, and no step says so.
            3 => {
                it.since = true;
                let command =
                    ["python3 fix.py", "rm src/old.ts", "mv src/a.ts src/b.ts", "sed -i s/a/b/ src/a.ts"][rng.to(4)];
                t.call(Tool::Run, command, CallState::Done, "no output", "");
                it.changed = Some(t.now() + 600);
                wrote.push(Wrote { path: "src/old.ts".into(), added: 0, removed: 3, new: false });
                ran_one = true;
                it.steps.push(command.into());
            }
            4 => {
                let command = ["git status", "npm run lint", "cat old.log", "ls"][rng.to(4)];
                let bad = rng.one_in(3);
                let (state, result) =
                    if bad { (CallState::Failed, "exit 1") } else { (CallState::Done, "1 failed, 3 passed") };
                t.call(Tool::Run, command, state, if command == "cat old.log" { result } else { "2 lines" }, "");
                ran_one = true;
                it.since |= command == "npm run lint";
                it.steps.push(format!("{command}: {result}"));
            }
            // What tests read as well, and what none reads.
            10 => {
                let path = ["package.json", "src/page.html", "README.md", "docs/plan.txt"][rng.to(4)];
                t.wrote(path, 1, 0, "");
                it.since |= ["package.json", "src/page.html"].contains(&path);
                it.steps.push(format!("edit {path}"));
            }
            11 => {
                let (tool, what) = [(Tool::Agent, "Round the week"), (Tool::Read, "src/till.ts")][rng.to(2)].clone();
                it.since |= tool == Tool::Agent;
                it.steps.push(format!("{tool:?}"));
                t.call(tool, what, CallState::Done, "", "");
            }
            _ => {
                tests(t, &mut it, rng, easy, exits, some);
                ran_one = true;
            }
        }
    }
    // Most who are done try it once more.
    if easy && rng.one_in(2) {
        tests(t, &mut it, rng, easy, exits, some);
        ran_one = true;
    }
    *went = it.went;
    t.ended.seen = ran_one.then_some(!beside);
    t.ended.wrote = if beside { vec![] } else { wrote };
    // The folder says it only when it was asked, and where another one was at work only of what a step named.
    t.ended.changed_at = if beside { by_step } else { it.changed }.filter(|_| ran_one);
    t.ends();
    let is = t.proof().and_then(|it| it.tests).map(|it| it.is);
    let green = is == Some(Stand::Passed);
    let stands = it.passed.is_some_and(|at| it.changed.is_none_or(|it| it < at));
    let fine = it.truth.values().all(|it| *it == Truth::Fine);
    let why = || format!("seed {seed}: {is:?}\n{:#?}\n{:?}, beside: {beside}, exits: {exits}", it.steps, it.truth);
    assert!(!green || fine, "green, and something failed or did not end. {}", why());
    assert!(!green || stands, "green, and it changed after the last run that went well. {}", why());
    assert!(!green || !beside, "green, and nobody knows what changed. {}", why());
    assert!(!green || !it.since, "green, and something else came after the tests. {}", why());
    assert!(!green || !it.elsewhere, "green, and they ran in another folder. {}", why());
    let certain = it.counts && !it.since && !*went;
    let has_to = it.plain && fine && stands && !beside && it.changed.is_some() && certain;
    assert!(!has_to || green, "all of it is plain, and it is not green. {}", why());
    // The other way round only this is asked: a red one is red for something.
    let red = is == Some(Stand::Failed);
    assert!(!red || it.hidden || it.truth.values().any(|it| *it == Truth::Bad), "red for nothing. {}", why());
    (green, has_to)
}

/// One command with tests in it.
fn tests(t: &mut Turn, it: &mut Told, rng: &mut Rng, easy: bool, exits: bool, (from, many): (usize, usize)) {
    let mut one = || {
        let nth = (from + rng.to(many)) % if easy { KNOWN } else { SUITES.len() };
        let ends = match rng.to(8) {
            0..=4 => Ends::Well,
            5 => Ends::Badly,
            6 => Ends::Broken,
            // Of one that says nothing nobody could tell this from a good end.
            _ if !SUITES[nth].known => Ends::Well,
            _ => Ends::Empty,
        };
        (nth, rng.one_in(4) as usize, ends)
    };
    let (first, second) = (one(), one());
    let folder = usize::from(!easy && rng.one_in(6));
    let how = if easy { 0 } else { rng.to(12) };
    let text = |it: (usize, usize, Ends)| SUITES[it.0].runs[it.1];
    let prints = |it: (usize, usize, Ends)| (SUITES[it.0].prints)(it.2);
    let (mut out, mut exit) = prints(first);
    let mut all = out.to_owned();
    let mut ran = vec![first];
    let last = |all: &str, n: usize| {
        let lines: Vec<_> = all.lines().collect();
        lines[lines.len().saturating_sub(n)..].join("\n")
    };
    let mut command = text(first).to_owned();
    match how {
        1..=3 => {
            let n = [1, 3, 20][how - 1];
            (command, all, exit) = (format!("{command} 2>&1 | tail -{n}"), last(&all, n), 0);
        }
        4 => {
            let has = |it: &&str| it.contains("passed");
            (command, all) =
                (format!("{command} | grep passed"), all.lines().filter(has).collect::<Vec<_>>().join("\n"));
            exit = i64::from(all.is_empty());
        }
        5 => (command, exit) = (format!("{command} || true"), 0),
        6 => (command, all, exit) = (format!("{command}; echo done"), format!("{all}\ndone"), 0),
        7 | 8 => {
            let sure = how == 7;
            command = format!("{command} {} {}", if sure { "&&" } else { ";" }, text(second));
            if !sure || exit == 0 {
                (out, exit) = prints(second);
                all = format!("{all}\n{out}");
                ran.push(second);
            }
        }
        9 => command = format!("cargo fmt && {command}"),
        _ => {}
    }
    if folder == 1 {
        command = format!("cd web && {command}");
    }
    let cut = !easy && rng.one_in(12);
    // The shell of some agents stays where one went, so nobody knows either where the next one ran.
    it.hidden |= !exits || folder == 1 || !matches!(how, 0 | 9..);
    it.plain &= exits && !cut && how == 0 && folder == 0 && ran.iter().all(|it| SUITES[it.0].known);
    let known = exits.then_some(exit);
    let state = match known {
        _ if cut => CallState::CutOff,
        Some(exit) if exit != 0 => CallState::Failed,
        _ => CallState::Done,
    };
    let (result, proven) = match cut {
        true => (String::new(), Proven::Exit),
        false => (nova_agents::ran(&command, &all, known), nova_agents::proven(&all, exits)),
    };
    it.steps.push(format!("{command}: {ran:?}, {state:?}, {result:?}, {proven:?}"));
    t.shows(proven, &command, state, &result, &all);
    let end = t.now() + 1_200;
    // Also the second one of two that did not come to it can have been one that nobody knows.
    if !SUITES[first.0].known || matches!(how, 7 | 8) && !SUITES[second.0].known {
        it.since = true;
    } else if !cut && ran.iter().any(|it| it.2 != Ends::Empty) {
        (it.since, it.elsewhere) = (false, folder == 1 || it.went);
        it.counts = ran.iter().any(|it| !SUITES[it.0].runs[0].starts_with("go "));
    }
    it.went |= folder == 1;
    for (nth, part, ends) in ran {
        let keys: Vec<_> = if part == 0 { vec![0, 1] } else { vec![1] };
        for part in keys.iter().map(|at| (nth, folder, *at)) {
            let still = it.well.get(&part).is_some_and(|at| it.changed.is_none_or(|it| it < *at));
            let was = it.truth.entry(part).or_default();
            *was = match ends {
                // The same went well just before, with nothing changed since: that still says how it is.
                _ if cut && (still || *was == Truth::Bad) => *was,
                _ if cut => Truth::Open,
                Ends::Well => Truth::Fine,
                Ends::Badly | Ends::Broken => Truth::Bad,
                Ends::Empty => *was,
            };
            if ends == Ends::Well && !cut {
                it.well.insert(part, end);
            }
        }
        if ends == Ends::Well && !cut {
            it.passed = Some(end);
        }
    }
}

/// A quarter of them, so that all four run side by side. `SEED` is one alone.
fn quarter(nth: u64) {
    let one = std::env::var("SEED").ok().and_then(|it| it.parse::<u64>().ok());
    let (mut green, mut has_to) = (0, 0);
    let (mut t, mut went) = (Turn::new(), false);
    let some = nth * TURNS / 4..(nth + 1) * TURNS / 4;
    for seed in one.map_or(some, |it| it..it + 1) {
        if seed % 10 == 0 {
            (t, went) = (Turn::new(), false);
        }
        let (is, had) = turn(&mut t, seed, &mut went);
        green += usize::from(is);
        has_to += usize::from(had);
    }
    println!("{green} green, and {has_to} of them had to be");
    assert!(one.is_some() || has_to > 200, "{has_to} say nothing of five thousand");
}

#[test]
fn nothing_is_green_that_is_not() {
    quarter(0);
}

#[test]
fn nothing_is_green_that_is_not_in_the_second_quarter() {
    quarter(1);
}

#[test]
fn nothing_is_green_that_is_not_in_the_third_quarter() {
    quarter(2);
}

#[test]
fn nothing_is_green_that_is_not_in_the_last_quarter() {
    quarter(3);
}
