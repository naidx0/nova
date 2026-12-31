//! A reading of the line that proves work on code: lines of real runners, printed here by the runners themselves, and turns in
//! which nothing says that all is well.
#![allow(clippy::unwrap_used)]

use crate::proof::Turn;
use nova_desk::Stand;
use nova_model::*;

fn stands(t: &mut Turn) -> String {
    t.ends();
    t.proof().map_or("no line".into(), |it| it.tests.map_or("nothing".into(), |it| format!("{:?}: {}", it.is, it.says)))
}

fn runs(t: &mut Turn, command: &str, out: &str, exit: i64, exits: bool) {
    let known = exits.then_some(exit);
    let state = if exits && exit != 0 { CallState::Failed } else { CallState::Done };
    t.shows(nova_agents::proven(out, exits), command, state, &nova_agents::ran(out, known), out);
}

fn after_a_change(command: &str, out: &str, exit: i64, exits: bool) -> String {
    let mut t = Turn::new();
    t.ended.seen = Some(true);
    t.wrote("src/till.ts", 3, 1, "");
    t.ended.changed_at = Some(t.now());
    runs(&mut t, command, out, exit, exits);
    stands(&mut t)
}

fn wrong(all: Vec<(String, String)>) {
    let green: Vec<_> = all.iter().filter(|it| it.1.starts_with("Passed")).collect();
    all.iter().for_each(|it| println!("{} => {}", it.0, it.1));
    assert!(green.is_empty(), "green: {green:#?}");
}

/// Each of these ended with 0 and ran not one test.
#[test]
fn nothing_is_green_where_no_test_ran() {
    let all = [
        (
            "npx jest -t nosuch",
            "Test Suites: 1 skipped, 0 of 1 total\nTests:       2 skipped, 2 total\nSnapshots:   0 total\nTime:        0.232 s\nRan all test suites.",
        ),
        ("npx jest --passWithNoTests nosuch", "No tests found, exiting with code 0"),
        (
            "npx vitest run -t nosuch",
            " Test Files  1 skipped (1)\n      Tests  2 skipped (2)\n   Start at  22:10:05\n   Duration  153ms (transform 72%, import 21%, worker 7%)",
        ),
        ("npx vitest run --passWithNoTests nosuch", "No test files found, exiting with code 0\n\nfilter: nosuch"),
        ("npx mocha -g nosuch", "\n\n  0 passing (1ms)\n"),
        (
            "pytest -q",
            "s                                                                        [100%]\n1 skipped in 0.00s",
        ),
        (
            "pytest",
            "collected 1 item\n\ntest_s.py s                                                              [100%]\n\n============================== 1 skipped in 0.01s ==============================",
        ),
        ("pnpm --filter nosuch test", "No projects matched the filters in \"/shop\""),
        ("pnpm -r test", ""),
        ("make test", "make: Nothing to be done for 'test'."),
        ("make test", "make: 'test' is up to date."),
        ("ctest -R nosuch", "Test project /shop\nNo tests were found!!!"),
        (
            "npm test",
            "\n> test\n> node --test\n\n# tests 0\n# suites 0\n# pass 0\n# fail 0\n# cancelled 0\n# skipped 0\n# todo 0\n# duration_ms 9.67748",
        ),
        (
            "gradle test",
            "> Task :compileTestJava NO-SOURCE\n> Task :testClasses UP-TO-DATE\n> Task :test NO-SOURCE\n\nBUILD SUCCESSFUL in 6s\n1 actionable task: 1 executed",
        ),
        (
            "cargo test --no-run",
            "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.10s\n  Executable unittests src/lib.rs (target/debug/deps/shop-1)",
        ),
        ("cargo test -- --list", "till::rounds: test\n\n1 test, 0 benchmarks"),
        ("cargo nextest list", "shop:\n    till::rounds"),
        ("pytest --collect-only -q", "test_a.py::test_a\ntest_a.py::test_b\n\n2 tests collected in 0.01s"),
        ("npx playwright test --list", "Listing tests:\n  a.spec.ts:3:5 › adds\nTotal: 1 test in 1 file"),
        ("npx jest --listTests", "/shop/src/a.test.js"),
        ("go test -list . ./...", "TestRounds\nok  \tshop/till\t0.012s"),
        ("go vet ./... && go test -c ./till", ""),
        ("npm test --help", "Test a package\n\nUsage:\nnpm test [-- <args>]"),
        ("npx vitest --version", "vitest/5.1.2 linux-x64 node-v22"),
        ("pytest --version", "pytest 9.2.0"),
        ("bundle exec rspec", "Finished in 0.00036 seconds (files took 0.06 seconds to load)\n0 examples, 0 failures"),
        ("mvn test", "[INFO] No tests to run.\n[INFO] BUILD SUCCESS"),
    ];
    wrong(all.iter().map(|it| (it.0.into(), after_a_change(it.0, it.1, 0, true))).collect());
}

/// The exit is hidden, or the agent does not say it, and what is printed says that something failed.
#[test]
fn nothing_is_green_where_the_end_says_that_something_failed() {
    let outs = [
        ("mvn", "[ERROR] Tests run: 9, Failures: 1, Errors: 0, Skipped: 0\n[INFO] BUILD FAILURE"),
        ("rspec", "9 examples, 1 failure"),
        ("phpunit", "FAILURES!\nTests: 9, Assertions: 12, Failures: 1."),
        (
            "dotnet",
            "Failed!  - Failed:     1, Passed:     8, Skipped:     0, Total:     9, Duration: 12 ms - till.dll (net9.0)",
        ),
        ("ctest", "89% tests passed, 1 tests failed out of 9"),
        ("mocha", "  8 passing (12ms)\n  1 failing\n\n  1) till\n       rounds:\n     AssertionError"),
        ("bun", " 8 pass\n 1 fail\n 9 expect() calls\nRan 9 tests across 2 files. [12.00ms]"),
        ("swift", "Executed 9 tests, with 1 failure (0 unexpected) in 0.012 (0.013) seconds"),
        ("vitest", " Test Files  2 passed (2)\n      Tests  9 passed (9)\n     Errors  1 error\n   Start at  10:12:01"),
        ("jest worker", "Test Suites: 1 failed, 1 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1 s"),
        ("pytest teardown", "ERROR tests/a.py::test_a - boom\n========= 9 passed, 1 error in 0.31s ========="),
        (
            "cargo then doc",
            "test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\nerror[E0425]: cannot find value `tax`\nerror: could not compile `shop` (test \"week\") due to 1 previous error",
        ),
        (
            "cargo two",
            "test result: FAILED. 8 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\nerror: test failed, to rerun pass `--lib`\ntest result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
        ),
        ("playwright", "Running 9 tests using 4 workers\n\n  1 interrupted\n  3 did not run\n  5 passed (12.3s)"),
        (
            "playwright error",
            "Error: tests/week.spec.ts: no tax\n\n  9 passed (12.3s)\n  1 error was not a part of any test, see above for details",
        ),
        ("node", "# tests 9\n# pass 8\n# fail 1\n# cancelled 0"),
        ("go", "ok  \tshop/till\t0.012s\nFAIL\tshop/week [build failed]\nFAIL"),
        ("killed", "test till::adds ... ok\n\nrunning 9 tests\nKilled"),
    ];
    let mut all = vec![];
    for (name, out) in outs {
        for (how, command, exits) in [
            ("no exit said", "npm test", false),
            ("tail", "npm test 2>&1 | tail -20", true),
            ("or true", "npm test || true", true),
        ] {
            all.push((format!("{name}, {how}"), after_a_change(command, out, 0, exits)));
        }
    }
    wrong(all);
}

/// Tests see what stands in these as well: a package more or less, a page, a table that they read.
#[test]
fn nothing_is_green_after_a_later_change_of_what_tests_read() {
    let good = "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1.2 s";
    let mut all = vec![];
    for path in ["package.json", "Cargo.toml", "src/page.html", "tests/fixtures.json", "src/page.css", "src/page.vue"] {
        let mut t = Turn::new();
        t.ended.seen = Some(true);
        t.wrote("src/till.ts", 3, 1, "");
        t.ended.changed_at = Some(t.now());
        runs(&mut t, "npm test", good, 0, true);
        t.wrote(path, 1, 1, "");
        all.push((path.into(), stands(&mut t)));
    }
    wrong(all);
}

/// All of its tests went well, and the runner ended with 1 for this, which the pipe hides.
#[test]
fn nothing_is_green_where_the_runner_says_that_it_fell_short() {
    let outs = [
        (
            "jest coverage",
            "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1 s\nJest: \"global\" coverage threshold for lines (80%) not met: 40%",
        ),
        (
            "vitest coverage",
            " Test Files  2 passed (2)\n      Tests  9 passed (9)\n   Duration  1s\nERROR: Coverage for lines (40%) does not meet global threshold (80%)",
        ),
        (
            "pytest coverage",
            "FAIL Required test coverage of 80% not reached. Total coverage: 40.00%\n============ 9 passed in 0.31s ============",
        ),
    ];
    wrong(outs.iter().map(|it| (it.0.into(), after_a_change("npm test 2>&1 | tail -20", it.1, 0, true))).collect());
}

/// It ran behind the turn while the code changed.
#[test]
fn nothing_is_green_that_changed_while_the_tests_ran() {
    let good = "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        30 s";
    let mut all = vec![];
    for (name, by_step, behind) in [
        ("a step, behind", true, true),
        ("a command", false, true),
        ("a second agent or a helper, in front", false, false),
    ] {
        let mut t = Turn::new();
        t.ended.seen = Some(true);
        t.wrote("src/till.ts", 3, 1, "");
        t.long("npm test", good, 60_000, behind);
        if by_step {
            t.wrote("src/week.ts", 3, 1, "");
        } else if behind {
            t.call(Tool::Run, "python3 fix.py", CallState::Done, "1 line", "");
        }
        t.ended.wrote = vec![Wrote { path: "src/week.ts".into(), added: 3, removed: 1, new: false }];
        t.ended.changed_at = Some(t.now() + 1_000);
        all.push((name.into(), stands(&mut t)));
    }
    wrong(all);
}

/// The code that changed lies here, and the tests of something else ran.
#[test]
fn nothing_is_green_for_the_tests_of_another_folder() {
    let good = "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1.2 s";
    let all = ["cd ../other && npm test", "npm --prefix ../other test"];
    wrong(all.iter().map(|it| ((*it).into(), after_a_change(it, good, 0, true))).collect());
}

/// Each part had to go well for the next one to begin, and the last one ended with 0: nothing is hidden there.
#[test]
fn the_line_stands_where_every_part_went_well() {
    let good = "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1.2 s";
    let of = |it: &str| (it.to_owned(), after_a_change(it, good, 0, true));
    let all = [
        "npm run build && npm test",
        "npm run lint && npm test",
        "npm ci && npm test",
        "npx tsc --noEmit && npx jest",
        "npm test && npm run build",
    ];
    let without: Vec<_> = all.iter().map(|it| of(it)).filter(|it| it.1 != "Passed: 9 tests passed").collect();
    assert!(without.is_empty(), "no line: {without:#?}");
}

/// The engine was started anew or killed in the turn, or is an older one: it says nothing about the folder. Then nobody knows
/// what this did after the tests.
#[test]
fn nothing_is_green_where_the_engine_says_nothing_and_something_ran_after_the_tests() {
    let good = "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1.2 s";
    let mut all = vec![];
    for why in [Why::CutOff, Why::Done] {
        for (tool, what) in [
            (Tool::Run, "python3 fix.py"),
            (Tool::Run, "git checkout main -- src/till.ts"),
            (Tool::Agent, "Round the week as well"),
            (Tool::Other("replace_symbol".into()), ""),
        ] {
            let mut t = Turn::new();
            t.wrote("src/till.ts", 3, 1, "");
            runs(&mut t, "npm test", good, 0, true);
            t.call(tool, what, CallState::Done, "", "");
            t.ended.why = why.clone();
            all.push((format!("{why:?}, {what}"), stands(&mut t)));
        }
    }
    wrong(all);
}

/// `npm run test --workspaces` behind `npm test`: the first package failed, both others passed, and npm ended with 1. What stands
/// here npm and jest printed themselves.
#[test]
fn the_end_of_what_a_script_prints_is_not_all_of_its_tests() {
    let end = "Tests:       2 passed, 2 total\nSnapshots:   0 total\nTime:        0.226 s\nRan all test suites.\n\n> c@1.0.0 test\n> jest --rootDir .\n\nTest Suites: 1 passed, 1 total\nTests:       2 passed, 2 total\nSnapshots:   0 total\nTime:        0.213 s\nRan all test suites.";
    let errors = "Ran all test suites.\nnpm error Lifecycle script `test` failed with error:\nnpm error code 1\nnpm error path /shop/a\nnpm error workspace a@1.0.0\nnpm error location /shop/a\nnpm error command failed\nnpm error command sh -c jest --rootDir .\n\n\n> b@1.0.0 test\n> jest --rootDir .\n\nTest Suites: 1 passed, 1 total\nTests:       2 passed, 2 total\nSnapshots:   0 total\nTime:        0.226 s\nRan all test suites.\n\n> c@1.0.0 test\n> jest --rootDir .\n\nTest Suites: 1 passed, 1 total\nTests:       2 passed, 2 total\nSnapshots:   0 total\nTime:        0.213 s\nRan all test suites.";
    let [says, colon] = ["exit 1", "EXIT: 1"].map(|it| format!("{end}\n{it}"));
    let all = [
        ("npm test 2>&1 | tail -13", end),
        ("npm test 2>&1 | tail -27", errors),
        ("npm test 2>&1 | tail -13; echo \"exit ${PIPESTATUS[0]}\"", &says),
        ("npm test 2>&1 | tail -13; echo \"EXIT: ${PIPESTATUS[0]}\"", &colon),
    ];
    wrong(all.iter().map(|it| (it.0.into(), after_a_change(it.0, it.1, 0, true))).collect());
}
