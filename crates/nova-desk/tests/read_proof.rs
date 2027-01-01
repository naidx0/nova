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
    t.shows(nova_agents::proven(out, exits), command, state, &nova_agents::ran(command, out, known), out);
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
#[ignore = "for the version after 0.0.12: docs/ideas/tests-that-nova-does-not-know.md"]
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

const GOOD: &str = "Test Suites: 2 passed, 2 total\nTests:       9 passed, 9 total\nTime:        1.2 s";

/// Code, then the tests, then this.
fn then(after: impl FnOnce(&mut Turn)) -> (Stand, String) {
    let mut t = Turn::new();
    t.ended.seen = Some(true);
    t.wrote("src/till.ts", 3, 1, "");
    t.ended.changed_at = Some(t.now());
    runs(&mut t, "npm test", GOOD, 0, true);
    after(&mut t);
    t.ends();
    t.proof().unwrap().tests.map_or((Stand::Never, "Nothing".into()), |it| (it.is, it.says))
}

fn passed() -> (Stand, String) {
    (Stand::Passed, "9 tests passed".into())
}

fn ran() -> (Stand, String) {
    (Stand::Unsaid, "The tests ran".into())
}

/// From the moment the tests began until the end came nothing but looking.
#[test]
fn only_looking_after_the_tests_leaves_them_green() {
    let mut wrong = vec![];
    let mut asks = |what: String, is: (Stand, String), has: (Stand, String)| {
        if is != has {
            wrong.push(format!("{what}: {is:?}"));
        }
    };
    for looks in [
        "git status",
        "git status -sb && git diff --stat",
        "git diff | head -40",
        "git log --oneline -5",
        "git add -A && git commit -qm 'Round the week'",
        "git -C shop add src/till.ts",
        "rg -n total src",
        "cat src/till.ts",
        "sed -n 1,20p src/till.ts",
        "ls -la src",
        "find src -name '*.ts'",
        "echo done",
        "npx jest src/till.test.ts",
    ] {
        let is = then(|t| runs(t, looks, if looks.starts_with("npx jest") { GOOD } else { "2 lines" }, 0, true));
        asks(looks.into(), is, passed());
    }
    for does in [
        "python3 fix.py",
        "git checkout -- src/week.ts",
        "git checkout main -- src/till.ts",
        "git stash",
        "git push -u origin main",
        "cp till.bak src/till.ts",
        "copy till.bak src\\till.ts",
        "npx prettier --write src",
        "npm run build",
        "npm uninstall decimal.js",
        "sed -i s/a/b/ src/till.ts",
        "sort -o src/list.ts src/list.ts",
        "find src -name '*.bak' -delete",
        "echo 'export {}' > src/till.ts",
        "git status; rm src/week.ts",
        "git diff --output=src/till.ts",
        "npx jest && python3 fix.py",
    ] {
        let is = then(|t| runs(t, does, "2 lines", 0, true));
        asks(does.into(), is.clone(), if does.starts_with("npx jest") { is } else { ran() });
        assert_ne!(then(|t| runs(t, does, GOOD, 0, true)).0, Stand::Passed, "{does}");
    }
    for (tool, what) in [(Tool::Read, "src/till.ts"), (Tool::Search, "total"), (Tool::Web, "https://jestjs.io")] {
        asks(what.into(), then(|t| _ = t.call(tool, what, CallState::Done, "2 lines", "")), passed());
    }
    for (tool, what) in [(Tool::Agent, "Round the week as well"), (Tool::Other("shop replace".into()), "till")] {
        asks(what.into(), then(|t| _ = t.call(tool, what, CallState::Done, "", "")), ran());
    }
    // It was not allowed, so it never was.
    asks("no".into(), then(|t| _ = t.call(Tool::Run, "python3 fix.py", CallState::Refused, "", "")), passed());
    for reads in ["README.md", "docs/plan.txt", "LICENSE", "LICENCE.txt", "2 files"] {
        let out = if reads == "2 files" { "@@ a.md\n+x\n@@ docs/b.txt\n+y" } else { "" };
        asks(reads.into(), then(|t| _ = t.wrote(reads, 1, 0, out)), passed());
    }
    for other in ["package.json", "src/list.txt", "prices.csv", "2 files"] {
        let out = if other == "2 files" { "@@ a.md\n+x\n@@ prices.csv\n+y" } else { "" };
        asks(other.into(), then(|t| _ = t.wrote(other, 1, 0, out)), ran());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Whoever works when the tests begin can change something under them, also when that began before.
#[test]
fn what_still_works_when_the_tests_begin_takes_the_green_away() {
    let mut t = Turn::new();
    t.ended.seen = Some(true);
    t.wrote("src/till.ts", 3, 1, "").long("python3 fix.py", "1 line", 60_000, true);
    runs(&mut t, "npm test", GOOD, 0, true);
    assert_eq!(stands(&mut t), "Unsaid: The tests ran");
    let mut t = Turn::new();
    t.ended.seen = Some(true);
    t.wrote("src/till.ts", 3, 1, "").long("python3 fix.py", "1 line", 500, false);
    runs(&mut t, "npm test", GOOD, 0, true);
    assert_eq!(stands(&mut t), "Passed: 9 tests passed");
}

/// Of a script nobody sees behind a pipe whether all of its lines are there. A runner has one end.
#[test]
fn behind_a_pipe_a_runner_can_be_green_and_a_script_cannot() {
    let of = |command: &str| after_a_change(command, GOOD, 0, true);
    for sure in
        ["npm test", "npx jest 2>&1 | tail -20", "bun test | tail -5; echo \"exit ${PIPESTATUS[0]}\"", "npm test | cat"]
    {
        assert_eq!(of(sure), "Passed: 9 tests passed", "{sure}");
    }
    for not in [
        "npm test 2>&1 | tail -20",
        "pnpm -r test | tail -20",
        "yarn test | tail",
        "bun run test | tail",
        "make test | tail -20",
        "./gradlew test | tail -20",
        "npm test | head -50",
        "npx jest | head -50",
        "npx jest | grep Tests",
    ] {
        assert_eq!(of(not), "Unsaid: The tests ran", "{not}");
    }
}

/// Green says how many passed, as somebody printed it. Without that nobody knows whether one ran.
#[test]
fn without_a_count_the_tests_only_ran() {
    for (command, out) in [
        ("go test ./...", "ok  \tshop/till\t0.012s"),
        ("make test", "Done: 40 passed"),
        ("npx jest", "Tests: 9 passed, 9 total\nError: the worker did not stop"),
        ("npx jest", "Tests: 9 passed, 9 total\nerror Command failed with exit code 1."),
        ("npx jest", "FAIL src/week.test.ts\n  the worker ran out of memory\nTests: 9 passed, 9 total"),
        ("npx jest", "Tests: 9 passed, 9 total\nexit 1\nTests: 9 passed, 9 total"),
        ("pytest", "Error: the worker is gone\n9 passed in 0.12s"),
        ("pytest; echo $?", "9 passed in 0.12s\n1"),
        (
            "npx jest | tail -20",
            "Error: the worker is gone\nTest Suites: 1 passed, 1 total\nTests:       9 passed, 9 total",
        ),
        ("make test || true", "Tests: 9 passed, 9 total\nmake: *** [Makefile:3: test] Error 2"),
        ("time pytest", "9 passed in 0.12s\nCommand exited with non-zero status 1"),
        ("pytest", "9 passed in 0.12s\nmake[1]: *** [Makefile:3: test] Error 2"),
        ("npm test; echo $?", "Tests: 9 passed, 9 total\n1"),
        ("npm test; echo \"rc=$?\"", "Tests: 9 passed, 9 total\nrc=1"),
    ] {
        assert_eq!(after_a_change(command, out, 0, true), "Unsaid: The tests ran", "{command}: {out}");
    }
    // These speak against nothing.
    for out in ["\nexit 0", "\n0", "\nFailures: 0", "\n  Error handling\n    \u{2713} says what failed (2 ms)"] {
        let is = after_a_change("npx jest", &format!("{GOOD}{out}"), 0, true);
        assert_eq!(is, "Passed: 9 tests passed", "{out}");
    }
    // What failed before is put right all the same: it is only not green.
    let mut t = Turn::new();
    t.wrote("src/till.go", 3, 1, "");
    runs(&mut t, "go test ./...", "--- FAIL: TestRounds (0.00s)\nFAIL", 1, true);
    runs(&mut t, "go test ./...", "ok  \tshop/till\t0.012s", 0, true);
    assert_eq!(stands(&mut t), "Unsaid: The tests ran");
}

/// The shell of some agents stays where it went.
#[test]
fn tests_of_another_folder_are_not_green_wherever_it_was_said() {
    for elsewhere in ["cd shop && npm test", "cd /shop && npx jest", "npm --prefix=shop test", "npx jest ../other"] {
        assert_eq!(after_a_change(elsewhere, GOOD, 0, true), "Unsaid: The tests ran", "{elsewhere}");
    }
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "");
    runs(&mut t, "cd ../other && ls", "2 lines", 0, true);
    runs(&mut t, "npm test", GOOD, 0, true);
    assert_eq!(stands(&mut t), "Unsaid: The tests ran");
    // Also where it went there in the turn before.
    let mut t = Turn::new();
    runs(&mut t, "cd ../other && ls", "2 lines", 0, true);
    t.ends();
    t.again();
    t.wrote("src/till.ts", 3, 1, "");
    runs(&mut t, "npm test", GOOD, 0, true);
    assert_eq!(stands(&mut t), "Unsaid: The tests ran");
}

/// What hides in a command that looks as if it only looks.
#[test]
fn what_writes_in_a_command_that_looks_is_seen() {
    let mut wrong = vec![];
    for does in [
        "cat src/a.ts > src/till.ts",
        "git show HEAD:src/till.ts > src/till.ts",
        "git diff >> src/till.ts",
        "ls | tee src/list.ts",
        "echo $(python3 fix.py)",
        "ls \"$(rm src/week.ts)\"",
        "ls `rm src/week.ts`",
        "git status & python3 fix.py",
        "git status\npython3 fix.py",
        "git log --output=src/till.ts",
        "git diff --ext-diff",
        "git -c alias.status='!rm x' status",
        "rg --pre ./fix.sh total src",
        "sed -n 'w src/till.ts' src/a.ts",
        "sed -n '1e python3 fix.py' src/a.ts",
        "sort src/a.ts -osrc/till.ts",
        "find . -fprint src/till.ts",
        "find . -name x -execdir rm {} +",
        "cat <<'X' > src/till.ts\nexport {}\nX",
        "test -f src/a.ts && mv src/a.ts src/b.ts",
        "Get-Content a.ts | Set-Content src/till.ts",
        "type a.ts > src\\till.ts",
        "gh pr checkout 7",
        "gh run rerun 7",
        "git commit -am x --amend && git reset --hard",
        "ls; (cd src && rm week.ts)",
        "if true; then rm src/week.ts; fi",
        "cat <(rm src/week.ts)",
        // To a shell of Windows the first string ends at the backslash.
        r#"ls "src\" ; rm src/week.ts ; echo "x\""#,
        "npx jest && npx prettier --write src",
        "npx jest; npx prettier --write src",
        "npx jest || python3 fix.py",
        "npx jest > src/till.ts",
        "npx jest & python3 fix.py",
    ] {
        let is = then(|t| runs(t, does, if does.starts_with("npx jest") { GOOD } else { "2 lines" }, 0, true));
        if is.0 == Stand::Passed {
            wrong.push(does);
        }
        // Alone, what comes after the tests in one command comes after them too.
        if does.starts_with("npx jest") && after_a_change(does, GOOD, 0, true).starts_with("Passed") {
            wrong.push(does);
        }
    }
    for both in ["cargo test && cargo fmt", "cargo test; cargo fmt --all"] {
        let out = "test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s";
        if after_a_change(both, out, 0, true).starts_with("Passed") {
            wrong.push(both);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Codex says with each command and with each file where it is, and goes nowhere with `cd`.
#[test]
fn tests_are_of_the_folder_of_the_work_where_the_agent_says_both() {
    let of = |wrote: &[(&str, &str, &str)], ran: &str| {
        let mut t = Turn::new();
        t.ended.seen = Some(true);
        for (at, target, out) in wrote {
            t.at = (*at).into();
            t.wrote(target, 3, 1, out);
        }
        if wrote.is_empty() {
            t.at = "/shop".into();
            runs(&mut t, "python3 fix.py", "1 line", 0, true);
            t.ended.wrote = vec![nova_model::Wrote { path: "src/till.ts".into(), added: 3, removed: 0, new: false }];
            t.ended.changed_at = Some(t.now());
        }
        t.at = ran.into();
        runs(&mut t, "npm test", GOOD, 0, true);
        stands(&mut t)
    };
    let one = ("/shop/src/till.ts", "src/till.ts", "");
    let two = ("/shop/web/a.ts", "2 files", "@@ web/a.ts\n+x\n@@ api/b.ts\n+y");
    let far = ("/other/a.ts", "/other/a.ts", "");
    let windows = ("C:\\shop\\src\\till.ts", "src\\till.ts", "");
    for (wrote, ran) in [(&[one][..], "/shop"), (&[one], "/shop/"), (&[two], "/shop"), (&[windows], "C:\\shop")] {
        assert_eq!(of(wrote, ran), "Passed: 9 tests passed", "{wrote:?} in {ran}");
    }
    let not = [
        (&[one][..], "/shop/src"),
        (&[one], "/other"),
        (&[one], "/sho"),
        (&[two], "/shop/web"),
        (&[one, far], "/shop"),
        // Nobody says where that is.
        (&[], "/shop"),
    ];
    for (wrote, ran) in not {
        assert_eq!(of(wrote, ran), "Unsaid: The tests ran", "{wrote:?} in {ran}");
    }
}

/// The usual end of a piece of work stays green: checks that write nothing into the sources. Each stands beside its sister that
/// writes there, or can.
#[test]
fn checks_after_the_tests_leave_them_green_and_what_mends_does_not() {
    let mut wrong = vec![];
    for (checks, writes) in [
        ("cargo check --all-targets", "cargo fix"),
        ("cargo build --release", "cargo build --config build.toml"),
        ("cargo clippy -p shop -- -D warnings", "cargo clippy --fix --allow-dirty"),
        ("cargo +nightly clippy 2>&1 | tail -5", "cargo +nightly clippy --fix"),
        ("cargo fmt --check", "cargo fmt"),
        ("cargo fmt --all -- --check", "cargo fmt --all"),
        ("npx tsc --noEmit", "npx tsc --init"),
        ("tsc -p .", "tsc -b"),
        ("tsc --noEmit -p web", "tsc --OutDir src"),
        ("npx eslint src", "npx eslint --fix src"),
        ("eslint .", "eslint . -o src/list.ts"),
        ("npx biome check src", "npx biome check --write src"),
        ("biome check .", "biome check --apply ."),
        ("ruff check .", "ruff check --fix ."),
        ("ruff check src", "ruff check --add-noqa src"),
        ("uv run ruff check", "uv run ruff check --config fix=true"),
        ("npx prettier --check .", "npx prettier --write ."),
        ("prettier --check src", "prettier --check --write src"),
        ("prettier -c src", "prettier src"),
        ("mypy src", "mypy --install-types src"),
        ("python3 -m mypy .", "stubgen src"),
        ("pyright", "pyright --createstub shop"),
        ("go build ./...", "go build -mod=mod ./..."),
        ("go vet ./...", "go vet -fix ./..."),
        ("cargo fmt --check && cargo clippy && git status", "cargo clippy && cargo fmt"),
    ] {
        let after = |does: &str| then(|t| runs(t, does, "2 lines", 0, true));
        if after(checks) != passed() {
            wrong.push(format!("{checks}: {:?}", after(checks)));
        }
        if after(writes) != ran() {
            wrong.push(format!("{writes}: {:?}", after(writes)));
        }
    }
    // Nobody knows what these begin.
    for other in ["npm run lint", "npm run typecheck", "yarn eslint .", "./tools/eslint .", "make check"] {
        let is = then(|t| runs(t, other, "2 lines", 0, true));
        if is != ran() {
            wrong.push(format!("{other}: {is:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // They can write all the same, by the settings of a project. So the engine has to have looked at the folder after them.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "");
    runs(&mut t, "npm test", GOOD, 0, true);
    runs(&mut t, "npx tsc", "no output", 0, true);
    assert_eq!(stands(&mut t), "Unsaid: The tests ran");
}

/// The pipe ends well whatever the first one did, and with that the second one begins. Its own count says nothing of the first.
#[test]
fn of_two_runs_in_one_command_the_first_is_not_hidden_behind_a_pipe() {
    for both in [
        "npx jest a 2>&1 | tail -3 && npx jest b 2>&1 | tail -20",
        "npx jest a | tail -3 && npx jest b",
        "npx vitest run a | cat && npx jest b && npx jest c",
    ] {
        let out = format!("Snapshots:   0 total\nTime:        1.2 s\nRan all test suites.\n{GOOD}");
        assert!(!after_a_change(both, &out, 0, true).starts_with("Passed"), "{both}");
    }
    assert_eq!(after_a_change("npx jest a && npx jest b | tail -20", GOOD, 0, true), "Passed: 9 tests passed");
}

/// What stands under grey when it is opened is true, and is no reproach where all went well.
#[test]
fn opened_the_grey_line_says_what_is_missing() {
    for (command, out, says) in [
        ("go test ./...", "ok  \tshop/till\t0.012s", "It does not say how many passed"),
        (
            "npx jest",
            "Error: no tax\nTests: 9 passed, 9 total",
            "9 passed. It printed something that speaks of an error",
        ),
        ("make test", "Done: 40 passed", "40 passed. Nova does not know who counted them"),
        ("cd shop && npm test", GOOD, "9 passed. Nova does not know whether they ran in the right folder"),
    ] {
        let mut t = Turn::new();
        t.ended.seen = Some(true);
        t.wrote("src/till.ts", 3, 1, "");
        runs(&mut t, command, out, 0, true);
        t.ends();
        assert_eq!(t.opens_tests().rest, says, "{command}");
    }
}
