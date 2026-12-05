import test from "node:test";
import assert from "node:assert/strict";
import { failures, report } from "./ci-test-report.mjs";

// The shape nextest writes (target/nextest/ci/junit.xml): a suite per test binary, a <failure> per failed test, and a
// <flakyFailure> for a run that failed and then passed on a retry.
const XML = `<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="4" failures="2" errors="0">
  <testsuite name="seq-shell::shell_suite" tests="3" failures="1">
    <testcase name="journey::a_turn_ends" classname="seq-shell::shell_suite" time="0.5"></testcase>
    <testcase name="browser::tests::stop_ends_the_runs_page" classname="seq-shell::shell_suite" time="19.7">
      <failure message="test failed" type="test failure">thread 'browser::tests::stop_ends_the_runs_page' panicked at crates/seq-shell/src/browser.rs:88:5:
the idle browser stayed open &amp; kept its page
note: run with RUST_BACKTRACE=1</failure>
    </testcase>
    <testcase name="live::flaky_one" classname="seq-shell::shell_suite" time="1.0"><flakyFailure message="test failed">x</flakyFailure></testcase>
  </testsuite>
  <testsuite name="nova-scenes" tests="1" failures="1">
    <testcase name="chat::perf_tests::one_small_frame" classname="nova-scenes" time="13.8"><failure message="test timed out" type="test failure"></failure></testcase>
  </testsuite>
</testsuites>`;

test("the failed tests of a nextest JUnit report, each with its binary and the line that says why", () => {
  assert.deepEqual(failures(XML), [
    { binary: "seq-shell::shell_suite", name: "browser::tests::stop_ends_the_runs_page", why: "the idle browser stayed open & kept its page", at: "crates/seq-shell/src/browser.rs:88:5" },
    { binary: "nova-scenes", name: "chat::perf_tests::one_small_frame", why: "test timed out", at: null },
  ]);
  assert.deepEqual(failures(XML.replace(/<failure[\s\S]*?<\/failure>/g, "").replace(/<failure [^>]*><\/failure>/g, "")), [], "a passing run (a flaky retry included) has none");
});

test("the report: one annotation per failure at its file and line, and a summary table; none for a green run", () => {
  const r = report(XML);
  assert.equal(r.annotations.length, 2);
  assert.equal(r.annotations[0], "::error file=crates/seq-shell/src/browser.rs,line=88::FAIL seq-shell::shell_suite browser::tests::stop_ends_the_runs_page: the idle browser stayed open & kept its page");
  assert.equal(r.annotations[1], "::error::FAIL nova-scenes chat::perf_tests::one_small_frame: test timed out");
  assert.equal(report(XML.replace("kept its page", "kept 100% of its page\nstill")).annotations[0].split("::").pop().endsWith("kept 100%25 of its page"), true, "a message escapes % (only its first line is kept)");
  assert.match(r.summary, /^### 2 tests failed\n/);
  assert.match(r.summary, /\| `nova-scenes` \| `chat::perf_tests::one_small_frame` \| test timed out \|/);
  assert.match(r.summary, /cargo nextest run -p seq-shell -E 'test\(=browser::tests::stop_ends_the_runs_page\)'/, "the command that reruns one failure");
  assert.deepEqual(report(XML.replace(/<failure[\s\S]*?<\/failure>/g, "").replace(/<failure [^>]*><\/failure>/g, "")), { annotations: [], summary: "" });
  // A native panic's path is relative to native/, and a Windows runner writes it with backslashes.
  const native = report(XML.replace("crates/seq-shell/src/browser.rs", "scenes\\src\\chat.rs"), { root: "native" });
  assert.match(native.annotations[0], /^::error file=native\/scenes\/src\/chat\.rs,line=88::/);
  assert.match(report(XML.replace("kept its page", "kept <its> page")).summary, /kept &lt;its&gt; page/, "markup in a message is shown, not rendered");
});
