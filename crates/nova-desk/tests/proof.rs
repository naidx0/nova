//! What proves work on code stands in one line at its end (decided 61): only what really ran, and only what ran after the
//! last change.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::{
    proof::Measured,
    sources::{Page, Read},
    *,
};

use crate::sees::World;

pub struct Turn {
    w: World,
    t: ThingId,
    run: Option<RunId>,
    pub ended: Ended,
    /// Where the next step says that it is.
    pub at: String,
}

const BAD: &str = "✕ a basket of three breads adds up like the till (4 ms)\n✕ a whole week adds up like the till (9 ms)\n\nTests: 2 failed, 46 passed, 48 total";

impl Turn {
    /// Another turn in the same session.
    pub fn again(&mut self) {
        self.run = Some(RunId(self.w.all[0].id()));
        self.ended = Ended { why: Why::Done, took: 27_000, ..Ended::default() };
    }

    pub fn now(&self) -> Ms {
        self.w.all[0].now
    }

    pub fn new() -> Self {
        let mut w = World::new(1);
        let t = w.thread(0, "Till");
        let run = Some(RunId(w.all[0].id()));
        Self { w, t, run, ended: Ended { why: Why::Done, took: 27_000, ..Ended::default() }, at: String::new() }
    }

    fn put(&mut self, mut body: Body) -> &mut Self {
        if let Body::Call(call) = &mut body {
            call.at = std::mem::take(&mut self.at);
        }
        self.w.all[0].now += 2_000;
        let item = self.w.all[0].item(self.t, self.run, body);
        self.w.all[0].write(vec![], vec![item]);
        self
    }

    pub fn call(&mut self, tool: Tool, target: &str, state: CallState, result: &str, out: &str) -> &mut Self {
        let (target, result, out) = (target.into(), result.into(), out.into());
        self.put(Body::Call(Call { tool, target, state, result, out, took: Some(1_200), ..Call::default() }))
    }

    /// A command that is over, with what it said.
    fn ran(&mut self, target: &str, result: &str, out: &str) -> &mut Self {
        let bad = result.starts_with("exit") || result.contains("failed");
        self.call(Tool::Run, target, if bad { CallState::Failed } else { CallState::Done }, result, out)
    }

    /// Such a command, of which only this says that it went well.
    fn shown(&mut self, proven: Proven, target: &str, result: &str) -> &mut Self {
        self.shows(proven, target, CallState::Done, result, "")
    }

    pub fn shows(&mut self, proven: Proven, target: &str, state: CallState, result: &str, out: &str) -> &mut Self {
        let (tool, target, result, out) = (Tool::Run, target.into(), result.into(), out.into());
        self.put(Body::Call(Call { tool, target, state, result, out, proven, took: Some(1_200), ..Call::default() }))
    }

    /// Tests that ran so long, behind the turn or in front of it.
    pub fn long(&mut self, target: &str, out: &str, took: i64, behind: bool) -> &mut Self {
        let (tool, target, result, state) =
            (Tool::Run, target.into(), nova_agents::ran(target, out, Some(0)), CallState::Done);
        self.put(Body::Call(Call {
            tool,
            target,
            out: out.into(),
            state,
            result,
            behind,
            took: Some(took),
            ..Call::default()
        }))
    }

    pub fn wrote(&mut self, target: &str, added: u32, removed: u32, out: &str) -> &mut Self {
        let changes = Some(Changes { files: 1, added, removed });
        let (tool, target, out, state) = (Tool::Write, target.into(), out.into(), CallState::Done);
        self.put(Body::Call(Call { tool, target, out, state, changes, took: Some(40), ..Call::default() }))
    }

    pub fn ends(&mut self) -> &mut Self {
        self.put(Body::Words { text: "Both round in one place now.".into(), done: true });
        let ended = self.ended.clone();
        self.put(Body::Ended(ended));
        self.w.rest();
        self
    }

    fn row(&self) -> usize {
        self.w.rows(self.t).len() - 1
    }

    pub fn proof(&self) -> Option<Proof> {
        self.w.app.desk.proof(self.t, self.row()).cloned()
    }

    /// How the tests stand, in words.
    fn tests(&self) -> Option<(Stand, String)> {
        self.proof().unwrap().tests.map(|it| (it.is, it.says))
    }

    fn opens(&mut self, part: Part) -> Option<Proves> {
        let end = self.w.app.desk.row(self.t, self.row()).unwrap().id.item;
        self.w.app.desk.unfold(self.t, RowId { item: end, part });
        self.w.act();
        self.w.rest();
        self.proof().unwrap().open
    }

    pub fn opens_tests(&mut self) -> TestRun {
        match self.opens(Part::Tests) {
            Some(Proves::Tests(it)) => it,
            it => panic!("{it:?}"),
        }
    }
}

fn is(is: Stand, says: &str) -> Option<(Stand, String)> {
    Some((is, says.into()))
}

#[test]
fn tests_count_when_they_ran_after_the_last_change() {
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"));
    let mut t = Turn::new();
    t.ran("npm test", "48 passed", "").wrote("src/till.ts", 3, 1, "").ends();
    assert_eq!(t.tests(), is(Stand::Changed, "Changed after the tests"));
    // Between two changes they prove nothing of the second.
    let mut t = Turn::new();
    t.wrote("a.ts", 3, 1, "").ran("npm test", "48 passed", "").wrote("b.ts", 1, 0, "").ends();
    assert_eq!(t.tests(), is(Stand::Changed, "Changed after the tests"));
    // What no test can see changes nothing in that.
    let mut t = Turn::new();
    t.wrote("a.ts", 3, 1, "").ran("npm test", "1 passed", "").wrote("README.md", 1, 0, "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "1 test passed"));
}

/// The folder says when a command wrote last, for no step does.
#[test]
fn what_a_command_wrote_after_the_tests_is_a_change_after_them() {
    let of = |after: Option<Ms>, more: Option<&str>| {
        let mut t = Turn::new();
        t.ran("python3 fix.py", "1 line", "").ran("npm test", "48 passed", "");
        let end = t.w.all[0].now + 1_200;
        if let Some(more) = more {
            t.ran(more, "1 line", "");
        }
        t.ended.wrote = vec![Wrote { path: "src/till.ts".into(), added: 3, removed: 1, new: false }];
        t.ended.changed_at = after.map(|it| end + it);
        t.ends().tests()
    };
    assert_eq!(of(Some(-2_000), Some("git status")), is(Stand::Passed, "48 tests passed"));
    // Whatever may write takes the green away, also when nothing of that is seen.
    assert_eq!(of(Some(-2_000), Some("python3 fix.py")), is(Stand::Unsaid, "The tests ran"));
    assert_eq!(of(Some(2_000), Some("python3 fix.py")), is(Stand::Changed, "Changed after the tests"));
    // From before Nova asked the folder: nobody knows it, unless only what writes nothing came after.
    assert_eq!(of(None, Some("python3 fix.py")), is(Stand::Unsaid, "The tests ran"));
    assert_eq!(of(None, Some("git status")), is(Stand::Passed, "48 tests passed"));
    assert_eq!(of(None, None), is(Stand::Passed, "48 tests passed"));
}

#[test]
fn code_that_changed_without_a_test_says_so() {
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm run build", "2 lines", "").ends();
    let it = t.proof().unwrap();
    assert_eq!(
        it.tests.as_ref().map(|it| (it.is, it.says.as_str(), it.opens())),
        Some((Stand::Never, "No tests ran", false))
    );
    assert_eq!((it.added, it.removed, it.files), (3, 1, 1));
    // Where some can have run, nobody says that none did.
    for (target, result) in [
        ("./run-tests.sh", "9 lines"),
        ("bash all.sh", "12 passed"),
        ("npx cypress run", "9 lines"),
        ("./gradlew build", "9 lines"),
        ("npm run ci", "9 lines"),
        ("tox", "9 lines"),
        ("make", "9 lines"),
        ("python3 all.py", "9 lines"),
        ("for it in a b; do npm test; done", "9 lines"),
    ] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(target, result, "").ends();
        assert_eq!(t.tests(), None, "{target}");
    }
    // What only reads an old log ran none, and that is said, also where an older engine took the log's count for its own.
    for result in ["1 failed", "12 passed", "3 lines"] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran("tail -5 old.log", result, "ok 1\n12 passed, 1 failed\nTook 2 s").ends();
        assert_eq!(t.tests(), is(Stand::Never, "No tests ran"), "{result}");
    }
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").call(Tool::Agent, "Try it", CallState::Done, "It is well", "").ends();
    assert_eq!(t.tests(), None, "who helped can have run some");
    // One that was not allowed never ran.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").call(Tool::Run, "npm test", CallState::Refused, "", "").ends();
    assert_eq!(t.tests(), is(Stand::Never, "No tests ran"));
}

#[test]
fn what_failed_and_was_not_put_right_stands_there() {
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "2 failed, 46 passed", BAD).ends();
    assert_eq!(t.tests(), is(Stand::Failed, "2 tests failed"));
    let open = t.opens_tests();
    assert_eq!((open.command.as_str(), open.took), ("npm test", Some(1_200)));
    assert_eq!(open.failed, ["a basket of three breads adds up like the till", "a whole week adds up like the till"]);
    assert_eq!((open.mended.len(), open.rest.as_str()), (0, "46 passed"));
    // Also when the last run was of others, and when it changed something since.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("cargo test -p till", "1 failed", "").ran(
        "cargo test -p shop",
        "9 passed",
        "",
    );
    assert_eq!(t.ends().tests(), is(Stand::Failed, "1 test failed"));
    let mut t = Turn::new();
    t.ran("npm test", "2 failed, 46 passed", BAD).wrote("src/till.ts", 3, 1, "").ends();
    assert_eq!(t.tests(), is(Stand::Failed, "2 tests failed"));
    // One that did not even begin says no number.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("cargo test", "exit 101", "error: it does not build").ends();
    assert_eq!(t.tests(), is(Stand::Failed, "The tests failed"));
}

#[test]
fn a_run_that_was_cut_off_or_hides_its_end_proves_nothing() {
    for state in [CallState::CutOff, CallState::Running] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").call(Tool::Run, "npm test", state, "", "ok 1").ends();
        assert_eq!(t.tests(), is(Stand::Unended, "The tests did not end"), "{state:?}");
    }
    // The same came to its end since, and others after it.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").call(Tool::Run, "npm test", CallState::CutOff, "", "");
    t.ran("npm test", "48 passed", "").ran("cargo test", "9 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "9 tests passed"));
    // A whole one from before the change does not count for one that was cut off after it.
    let mut t = Turn::new();
    t.ran("npm test", "48 passed", "").wrote("a.ts", 1, 0, "").call(Tool::Run, "npm test", CallState::CutOff, "", "");
    assert_eq!(t.ends().tests(), is(Stand::Changed, "Changed after the tests"));
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("cargo test | tail -3", "3 lines", "").ends();
    assert_eq!(t.tests(), is(Stand::Unsaid, "The tests ran"));
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").shown(Proven::Count, "cargo test | tail -3", "9 passed").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "9 tests passed"), "it says so itself");
    // What stood over that is cut away, and can have said that one failed.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npx playwright test | tail -1", "9 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Unsaid, "The tests ran"));
    // Only some of its lines were picked out, or its agent only says that it is over.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").shown(Proven::Count, "cargo test | grep passed", "9 passed").ends();
    assert_eq!(t.tests(), is(Stand::Unsaid, "The tests ran"));
    // The count of the second says nothing of the first.
    for first in ["./run-tests.sh", "npm test"] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").shown(Proven::Count, &format!("{first}; cargo test"), "9 passed").ends();
        assert!(t.tests().is_none_or(|it| it.0 == Stand::Unsaid), "{first}: {:?}", t.tests());
    }
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").shown(Proven::Nothing, "cargo test", "9 lines").ends();
    assert_eq!(t.tests(), is(Stand::Unsaid, "The tests ran"));
}

#[test]
fn opened_the_tests_say_what_failed_before_and_passes_now() {
    let mut t = Turn::new();
    t.ran("npm test", "2 failed, 46 passed", BAD)
        .wrote("src/till.ts", 3, 1, "")
        .ran("npm test", "48 passed", "")
        .ends();
    let open = t.opens_tests();
    assert_eq!(open.mended, ["a basket of three breads adds up like the till", "a whole week adds up like the till"]);
    assert_eq!((open.failed.len(), open.rest.as_str()), (0, "46 more, all passed before too"));
    // Fewer than before: one of them can be gone, and then it passes nowhere.
    let mut t = Turn::new();
    t.ran("npm test", "2 failed, 46 passed", BAD)
        .wrote("src/till.ts", 3, 1, "")
        .ran("npm test", "46 passed", "")
        .ends();
    assert_eq!(t.opens_tests().mended, [""; 0]);
    // Without a name in the output there is none.
    let mut t = Turn::new();
    t.ran("npm test", "2 failed, 46 passed", "..x.x").wrote("a.ts", 3, 1, "").ran("npm test", "48 passed", "").ends();
    assert_eq!((t.opens_tests().mended, t.proof().unwrap().tests.unwrap().says), (vec![], "48 tests passed".into()));
}

#[test]
fn the_names_of_what_failed_are_read_as_each_program_prints_them() {
    for (program, out, name) in [
        ("cargo test", "test till::rounds ... FAILED\ntest till::adds ... ok", "till::rounds"),
        ("cargo nextest run", "        FAIL [   0.005s] (3/9) shop till::rounds", "shop till::rounds"),
        ("go test ./...", "--- FAIL: TestRounds (0.00s)\n    till_test.go:9: off", "TestRounds"),
        ("pytest", "FAILED tests/till.py::test_rounds - assert 1 == 2", "tests/till.py::test_rounds"),
        ("npm test", "not ok 3 - it rounds", "it rounds"),
        ("npm test", "   × it rounds 14ms", "it rounds"),
    ] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(program, "1 failed, 8 passed", out).ends();
        assert_eq!(t.opens_tests().failed, [name], "{program}");
    }
}

#[test]
fn a_turn_that_changed_no_code_keeps_its_line() {
    let mut t = Turn::new();
    t.wrote("README.md", 3, 1, "").wrote("shop.png", 0, 0, "").ran("ls", "", "README.md").ends();
    assert_eq!(t.proof(), None);
    let told = t.w.app.desk.told(t.t, t.row()).unwrap();
    assert_eq!(told.end.unwrap().says, "Done", "how long stands in the line of its work (#755, number 182)");
    // And one that only answers.
    let mut t = Turn::new();
    t.ends();
    assert_eq!(t.proof(), None);
}

/// Who changes `Cargo.toml` or a page and then runs the tests wants to see them there, or what it measured before and after.
#[test]
fn files_that_are_no_code_are_work_on_code_when_something_was_tried_with_them() {
    let mut t = Turn::new();
    t.wrote("Cargo.toml", 3, 1, "").ran("npm test", "48 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"));
    let proof = t.proof().unwrap();
    assert_eq!((proof.added, proof.removed, proof.files), (3, 1, 1));
    let told = t.w.app.desk.told(t.t, t.row()).unwrap();
    assert_eq!((told.end, told.says_took), (None, false), "as under all work on code");
    // Each of its files counts, for there is no other.
    let mut t = Turn::new();
    t.wrote("page.html", 3, 1, "").ran("npm test", "48 passed", "").wrote("page.html", 1, 1, "").ends();
    assert_eq!(t.tests(), is(Stand::Changed, "Changed after the tests"));
    let mut t = Turn::new();
    t.wrote("page.html", 3, 1, "").ran("npm test", "2 failed", BAD).ends();
    assert_eq!(t.tests(), is(Stand::Failed, "2 tests failed"));
    // Beside code a page does not: what the tests saw is as it was.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").wrote("README.md", 1, 1, "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"));
    // A number that was measured twice is enough, and then it is said that no tests ran.
    let mut t = Turn::new();
    t.ended.numbers = vec![week("612", "214", [1, 3])];
    t.ran("npm run bench", "", "Print a week: 612 ms").wrote("prices.json", 3, 1, "");
    t.ran("npm run bench", "", "Print a week: 214 ms").ends();
    assert_eq!((t.proof().unwrap().numbers.len(), t.tests()), (1, is(Stand::Never, "No tests ran")));
    // Tests without a change have nothing to prove.
    let mut t = Turn::new();
    t.ran("npm test", "48 passed", "").ends();
    assert_eq!(t.proof(), None);
}

/// Of those that have a name of their own, and of what stands before them.
#[test]
fn what_people_type_for_their_tests_is_known() {
    for target in [
        "uv run pytest",
        "uv run pytest -q tests/till.py",
        "poetry run pytest",
        "./gradlew test",
        "./mvnw test",
        "cargo fmt && cargo test",
        "cargo fmt --all && cargo test",
        "bundle exec rspec",
    ] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(target, "9 passed", "").ends();
        assert_eq!(t.tests(), is(Stand::Passed, "9 tests passed"), "{target}");
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(target, "exit 1", "").ends();
        assert_eq!(t.tests(), is(Stand::Failed, "The tests failed"), "{target}");
    }
}

/// "npm run test" passes, and "npm run test:e2e" is another thing that only begins with the same letters.
#[test]
fn a_failure_is_put_right_only_by_the_same_tests_or_by_more_of_them() {
    let of = |bad: &str, good: &str| {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(bad, "1 failed", "").ran(good, "48 passed", "").ends();
        t.tests()
    };
    for (bad, good) in [
        ("npm run test:e2e", "npm run test"),
        ("cargo test -p till", "cargo test -p shop"),
        ("cargo test", "cargo test -p shop"),
        ("cargo test -- --ignored", "cargo test"),
        ("go test ./...", "go test"),
        ("cd web && npm test", "cd shop && npm test"),
        ("npm test -- a", "npm test -- ab"),
        ("npm test -- a; cargo test", "npm test"),
    ] {
        assert_eq!(of(bad, good), is(Stand::Failed, "1 test failed"), "{bad}, then {good}");
    }
    for (bad, good) in [
        ("npm test", "npm test"),
        ("npm test -- a", "npm test"),
        ("cargo test -p till", "cargo test"),
        ("npm test 2>&1 | tail -20", "npm test"),
        ("cargo test", "cargo fmt && cargo test"),
    ] {
        assert_eq!(of(bad, good), is(Stand::Passed, "48 tests passed"), "{bad}, then {good}");
    }
    // Put right as well, and not green: those are the tests of another folder.
    let elsewhere = of("cd web && npm test -- a", "cd web && npm test");
    assert_eq!(elsewhere, is(Stand::Unsaid, "The tests ran"));
}

/// Tests can be in it, it failed, and nobody knows whether it was they.
#[test]
fn where_something_with_tests_in_it_failed_nothing_is_said() {
    for bad in ["npm run lint && npm run test:e2e", "./run-tests.sh", "npx cypress run", "./gradlew build"] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").ran(bad, "exit 1", "").ends();
        assert_eq!(t.tests(), None, "{bad} after it");
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(bad, "exit 1", "").ran("npm test", "48 passed", "").ends();
        assert_eq!(t.tests(), None, "{bad} before it");
        // The same went well since.
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(bad, "exit 1", "").ran(bad, "9 lines", "").ran(
            "npm test",
            "48 passed",
            "",
        );
        assert_eq!(t.ends().tests(), is(Stand::Passed, "48 tests passed"), "{bad} twice");
    }
    // What runs no tests can fail as it likes.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm run lint", "exit 1", "").ran("npm test", "48 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"));
}

/// Another agent worked in the same folder, or git did not come back: what a command changed after the tests nobody knows.
#[test]
fn where_nobody_knows_what_changed_nothing_is_green() {
    let mut t = Turn::new();
    t.ended.seen = Some(false);
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Unsaid, "The tests ran"));
    assert_eq!(t.opens_tests().rest, "48 passed. Nova could not see whether something changed after them");
    let mut t = Turn::new();
    t.ended.seen = Some(true);
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"));
    // What is known stays.
    let mut t = Turn::new();
    t.ended.seen = Some(false);
    t.ran("npm test", "48 passed", "").wrote("src/till.ts", 3, 1, "").ends();
    assert_eq!(t.tests(), is(Stand::Changed, "Changed after the tests"));
}

/// With a whole plan the same counts for all its turns. What nobody saw in one that was over before the tests ran lay there when
/// they did, and takes nothing from them.
#[test]
fn of_a_plan_only_what_nobody_saw_since_the_tests_takes_the_green() {
    for (first, last, stands) in
        [(false, true, is(Stand::Passed, "48 tests passed")), (true, false, is(Stand::Unsaid, "The tests ran"))]
    {
        let mut t = Turn::new();
        t.ended.seen = Some(first);
        t.wrote("src/till.ts", 3, 1, "").ends();
        let run = t.run.unwrap();
        t.again();
        t.ended.seen = Some(last);
        let files = vec![nova_model::Wrote { path: "src/till.ts".into(), added: 3, removed: 1, new: false }];
        let turns = [run, t.run.unwrap()];
        t.ended.plan = Some(Box::new(Through { from: 1, turns, steps: 2, helpers: 0, took: 54_000, files, unsure: 0 }));
        t.ran("npm test", "48 passed", "").ends();
        assert_eq!(t.tests(), stands);
        assert_eq!(t.proof().unwrap().plan.unwrap(), "2 steps in 54 s");
    }
}

#[test]
fn where_there_was_no_test_none_ran() {
    for (target, result) in [("cargo test nosuch", "0 passed"), ("go test ./...", "no tests")] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran(target, result, "").ends();
        assert_eq!(t.tests(), is(Stand::Never, "No tests ran"), "{target}");
        // It takes nothing from the run before it.
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").ran(target, result, "").ends();
        assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"), "{target}");
    }
    // It broke before it came to the first one.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").call(Tool::Run, "cargo test", CallState::Failed, "0 passed", "").ends();
    assert_eq!(t.tests(), is(Stand::Failed, "The tests failed"));
}

/// Ends that were kept before still have such numbers.
#[test]
fn a_number_of_what_tests_or_builds_is_none() {
    let of = |target: &str| {
        let mut t = Turn::new();
        t.ran(target, "1 line", "").wrote("a.ts", 1, 0, "").ran(target, "1 line", "");
        t.ended.numbers = vec![Measured { command: target.into(), ..week("12", "15", [1, 3]) }];
        t.ends().proof().unwrap().numbers.len()
    };
    assert_eq!([of("npm run bench"), of("npx vitest run"), of("npm run build")], [1, 0, 0]);
}

/// The words of an output count only when the command ran tests. One that reads an old log ran none, whatever stands in it.
#[test]
fn a_command_that_only_reads_what_tests_said_ran_none() {
    for reads in ["cat old.log", "tail -n 20 target/tests.log", "grep -n failed old.log", "gh run view 7 --log"] {
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").call(Tool::Run, reads, CallState::Done, "1 failed", BAD).ends();
        assert!(t.tests().is_none_or(|it| it.0 == Stand::Never), "{reads}: {:?}", t.tests());
        // The run before it still says how the tests stand.
        let mut t = Turn::new();
        t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "");
        t.call(Tool::Run, reads, CallState::Done, "1 failed", BAD).ends();
        assert_eq!(t.tests(), is(Stand::Passed, "48 tests passed"), "{reads}");
    }
    // Real tests are red behind a tail too.
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm test | tail -n 5", "2 failed", BAD).ends();
    assert_eq!(t.tests(), is(Stand::Failed, "2 tests failed"));
}

/// "Where a turn changed code and also looked things up, this line stands and the sources line does not": also where the engine,
/// which knows no tests, took new pages for an answer that was looked up.
#[test]
fn under_work_on_code_nothing_says_where_an_answer_comes_from() {
    let read = || {
        let page = Page { n: 1, address: "https://sea.example/ferry".into(), ..Page::default() };
        Some(Box::new(Read { pages: vec![page], stands: true, ..Read::default() }))
    };
    let lines = |t: &Turn| t.w.rows(t.t).iter().filter(|it| matches!(it, Is::Read { .. })).count();
    let mut t = Turn::new();
    t.ended.read = read();
    t.wrote("page.html", 30, 0, "").ran("npm test", "48 passed", "").ends();
    assert_eq!((t.tests(), lines(&t)), (is(Stand::Passed, "48 tests passed"), 0));
    assert_eq!(t.w.app.desk.looked_up(t.t, t.row()), None);
    // Without a test it is an answer that was looked up.
    let mut t = Turn::new();
    t.ended.read = read();
    t.wrote("page.html", 30, 0, "").ends();
    assert_eq!((t.proof(), lines(&t)), (None, 1));
}

/// Under an answer without files the tests stand in its quiet line, and there the same holds.
#[test]
fn the_quiet_line_says_nothing_of_tests_that_is_not_sure_either() {
    let of = |runs: &[(&str, &str)]| {
        let mut t = Turn::new();
        for (target, result) in runs {
            t.ran(target, result, "");
        }
        t.ends();
        let told = t.w.app.desk.told(t.t, t.row()).unwrap();
        told.end.unwrap().tests
    };
    assert_eq!(of(&[("npm test", "48 passed")]), "48 tests passed");
    assert_eq!(of(&[("npm run test:e2e", "1 failed"), ("npm run test", "48 passed")]), "1 test fails");
    assert_eq!(of(&[("npm test -- a", "1 failed"), ("npm test", "48 passed")]), "48 tests passed");
    assert_eq!(of(&[("npx playwright test | tail -1", "9 passed")]), "");
    assert_eq!(of(&[("cargo test nosuch", "0 passed")]), "");
}

/// A long turn, with three hundred runs that failed and each of them again when it went well. Many are held against many, so no
/// command may be read anew for that.
#[test]
fn what_was_put_right_is_found_quickly_in_a_long_turn() {
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "");
    for nth in 0..300 {
        t.ran(&format!("cargo test one_{nth}"), "1 failed", "");
    }
    for nth in 0..300 {
        t.ran(&format!("cargo test one_{nth}"), "1 passed", "");
    }
    t.ends();
    let from = std::time::Instant::now();
    let shown = t.opens_tests();
    let took = from.elapsed();
    assert_eq!((shown.failed.len(), t.tests()), (0, is(Stand::Passed, "1 test passed")));
    println!("{took:?}");
    assert!(took.as_millis() < 1_500, "{took:?}");
}

/// What stands in the one line stands in no other.
#[test]
fn how_it_ended_and_the_tests_are_said_once() {
    let mut t = Turn::new();
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "48 passed", "").ends();
    let told = t.w.app.desk.told(t.t, t.row()).unwrap();
    assert_eq!((told.end, told.says_took, told.took), (None, false, 27_000), "how long stands with what one points at");
    let mut t = Turn::new();
    t.ended.why = Why::Stopped;
    t.wrote("src/till.ts", 3, 1, "").ran("npm test", "2 failed", "").ends();
    let rows = t.w.rows(t.t);
    let over = rows.iter().find_map(|it| if let Is::Over(it, _) = it { Some(it.clone()) } else { None }).unwrap();
    assert_eq!(over.tests, "");
    assert_eq!(t.tests(), is(Stand::Failed, "2 tests failed"));
}

fn week(before: &str, after: &str, runs: [u64; 2]) -> Measured {
    Measured {
        command: "npm run bench".into(),
        name: "Print a week".into(),
        before: before.into(),
        after: after.into(),
        unit: "ms".into(),
        runs,
    }
}

#[test]
fn numbers_of_two_places_are_none() {
    let of = |between: &str| {
        let mut t = Turn::new();
        t.ran("npm run bench", "1 line", "").wrote("a.ts", 1, 0, "").ran(between, "no output", "");
        let first = t.w.all[0].file.items[&t.t].iter().map(|i| i.n).min().unwrap();
        t.ran("npm run bench", "1 line", "");
        t.ended.numbers = vec![week("612", "214", [first, first + 3])];
        t.ends().proof().unwrap().numbers.len()
    };
    assert_eq!(of("git status"), 1);
    assert_eq!(of("cd ../till"), 0, "the second one ran somewhere else");
}

#[test]
fn one_of_the_three_is_open_at_a_time_and_a_second_press_closes_it() {
    let mut t = Turn::new();
    t.ran("npm run bench", "1 line", "").wrote("a.ts", 1, 0, "+one").ran("npm run bench", "1 line", "");
    let first = t.w.all[0].file.items[&t.t].iter().map(|i| i.n).min().unwrap();
    t.ended.numbers = vec![week("612", "214", [first, first + 2])];
    t.ran("npm test", "4 passed", "").ends();
    assert_eq!(t.proof().unwrap().open, None);
    assert!(matches!(t.opens(Part::Tests), Some(Proves::Tests(_))));
    assert_eq!(t.opens(Part::Numbers), Some(Proves::Numbers));
    assert!(matches!(t.opens(Part::Lines), Some(Proves::Lines(..))));
    assert_eq!(t.opens(Part::Lines), None);
    // With the press itself: no news from the engine has to come first.
    let end = t.w.app.desk.row(t.t, t.row()).unwrap().id.item;
    for part in [Part::Tests, Part::Numbers, Part::Lines] {
        t.w.app.desk.unfold(t.t, RowId { item: end, part });
        assert!(t.proof().unwrap().open.is_some(), "{part:?}");
    }
}

#[test]
fn opened_the_lines_say_each_file_with_its_first_change() {
    let mut t = Turn::new();
    let till = "@@ Line 12\n export function total() {\n-  return old;\n+  return new;\n }\n@@ Line 40\n-later";
    t.wrote("src/money.ts", 2, 0, "+one\n+two\n+");
    t.wrote("src/till.ts", 1, 2, till).wrote("src/till.ts", 9, 0, "@@ Line 1\n+the second one");
    // Codex says only how many a patch changed, and names them in it.
    t.wrote("2 files", 3, 1, "@@ src/a.ts\n@@ Line 4\n-old\n+new\n@@ notes.md\n+x\n+y");
    t.ended.wrote = vec![Wrote { path: "made/list.ts".into(), added: 5, removed: 0, new: false }];
    t.ends();
    let it = t.proof().unwrap();
    assert_eq!((it.added, it.removed, it.files), (20, 3, 5));
    let Some(Proves::Lines(all, 0)) = t.opens(Part::Lines) else { panic!("{:?}", t.proof()) };
    let says: Vec<_> = all.iter().map(|it| (&*it.path, it.added, it.removed, it.first.join("|"))).collect();
    assert_eq!(
        says,
        [
            ("src/till.ts", 10, 2, "-  return old;|+  return new;".into()),
            ("made/list.ts", 5, 0, String::new()),
            ("src/money.ts", 2, 0, "+one|+two".into()),
            ("src/a.ts", 1, 1, "-old|+new".into()),
            ("notes.md", 2, 0, "+x|+y".into()),
        ]
    );
}

/// An old talk comes with the last line of each step. What is opened is asked for, and stands there a moment later.
#[test]
fn an_older_talk_says_the_same_and_gets_the_rest_when_it_is_opened() {
    let mut t = Turn::new();
    let much = format!("{BAD}\n{}", "Snapshots: 0 total\n".repeat(30));
    t.ran("npm test", "2 failed, 46 passed", &much);
    let lines = "+one\n+two\n+three\n".repeat(20);
    t.wrote("src/till.ts", 60, 0, &lines).ran("npm test", "48 passed", &much.replace("✕", "✓")).ends();
    let was = t.proof();
    let ran = t.w.all[0].file.items[&t.t][0].id;
    let said = |t: &Turn| t.w.app.desk.command(t.t, ran).map(|it| it.1.lines().count());
    assert_eq!(said(&t), Some(34));
    let other = t.w.thread(0, "Other");
    t.w.app.desk.go(View::Thing(other));
    t.w.rest();
    t.w.app.now += 301_000;
    t.w.rest();
    t.w.away(0);
    t.w.app.desk.go(View::Thing(t.t));
    t.w.act();
    assert_eq!(said(&t), Some(4), "it was put away for so long that its steps are cut");
    assert_eq!(t.proof(), was);
    // Its computer sleeps: what is not here is not said, and that there is more is.
    let end = t.w.app.desk.row(t.t, t.row()).unwrap().id.item;
    let tests = RowId { item: end, part: Part::Tests };
    t.w.app.desk.unfold(t.t, tests);
    t.w.act();
    assert!(matches!(t.proof().unwrap().open, Some(Proves::Tests(it)) if it.mended.is_empty()));
    assert!(t.w.app.desk.lacks_lines(t.t, tests).is_some());
    t.w.app.link_anew(&mut t.w.all, 0);
    t.w.rest();
    assert!(matches!(t.proof().unwrap().open, Some(Proves::Tests(it)) if it.mended.len() == 2));
    let Some(Proves::Lines(all, 0)) = t.opens(Part::Lines) else { panic!("{:?}", t.proof()) };
    assert_eq!(all[0].first.len(), 6);
}
