// Run: node --test scripts/flaky.test.mjs
// Known flaky tests (scripts/flaky.json): a listed open test is retried once and reported flaky when the retry passes; it fails when
// it fails twice; an unlisted failure, a resolved entry and a failure that cannot be named are never retried. The last cases run a
// real `node --test` step through verify.mjs's runner on planted test files.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { validate, openEntries, failedNodeTests, retryPlan, namePattern, addDays, isExpired, expiredEntries, EXPIRY_DAYS } from "./flaky.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "flaky-test-"));
test.after(() => fs.rmSync(tmp, { recursive: true, force: true }));

test("the committed list is valid and names files that exist", () => {
  const json = JSON.parse(fs.readFileSync(path.join(ROOT, "scripts/flaky.json"), "utf8"));
  assert.deepEqual(validate(json), []);
  for (const e of json.tests.filter((x) => x.kind === "node")) assert.ok(fs.existsSync(path.join(ROOT, e.file)), e.file);
  for (const e of json.tests.filter((x) => x.kind === "node")) assert.ok(fs.readFileSync(path.join(ROOT, e.file), "utf8").includes(e.name), `${e.file} has a test named "${e.name.slice(0, 50)}"`);
  assert.ok(json.tests.some((e) => e.status === "resolved") && json.tests.some((e) => e.status === "open"));
  // Ticket 30: an open entry lives ${EXPIRY_DAYS} days from its date unless it carries a reason for the renewal.
  for (const e of json.tests.filter((x) => x.status === "open")) assert.ok(e.expires === addDays(e.date, EXPIRY_DAYS) || e.renewed, `${e.name}: expires is date + ${EXPIRY_DAYS} days`);
});

test("validation: every entry has a reason, an owner, a date and a status; a resolved one names its fix", () => {
  const ok = { kind: "node", file: "a.test.mjs", name: "n", reason: "r", owner: "o", date: "2026-10-30", expires: "2026-11-06", status: "open" };
  assert.deepEqual(validate({ tests: [ok] }), []);
  assert.match(validate({ tests: [{ ...ok, reason: "" }] }).join(), /reason is missing/);
  assert.match(validate({ tests: [{ ...ok, owner: undefined }] }).join(), /owner is missing/);
  assert.match(validate({ tests: [{ ...ok, date: "Oct 30" }] }).join(), /YYYY-MM-DD/);
  assert.match(validate({ tests: [{ ...ok, status: "resolved" }] }).join(), /names the commit/);
  assert.match(validate({ tests: [{ ...ok, kind: "cargo" }] }).join(), /names its package/);
  assert.deepEqual(validate({ tests: [{ ...ok, status: "resolved", fixed: "abc123" }] }), []);
});

// Ticket 30 (flakes that expire): an open entry has an expiry, date + 7 days; a later one needs a reason; past it, verify stops retrying.
test("expiry: an open entry needs an expires day (date + 7); a longer life needs a renewed reason; a resolved entry needs none", () => {
  const ok = { kind: "node", file: "a.test.mjs", name: "n", reason: "r", owner: "o", date: "2026-10-30", expires: "2026-11-06", status: "open" };
  const { expires: _, ...none } = ok;
  assert.match(validate({ tests: [none] }).join(), /expires is missing/);
  assert.match(validate({ tests: [{ ...ok, expires: "Nov 6" }] }).join(), /expires is YYYY-MM-DD/);
  assert.match(validate({ tests: [{ ...ok, expires: "2026-11-07" }] }).join(), /renewed/, "8 days with no reason");
  assert.deepEqual(validate({ tests: [{ ...ok, expires: "2026-11-20", renewed: "waiting on the provider fake rewrite" }] }), []);
  assert.match(validate({ tests: [{ ...ok, expires: "2026-11-20", renewed: "  " }] }).join(), /renewed/);
  assert.match(validate({ tests: [{ ...ok, expires: "2026-10-29" }] }).join(), /before its date/);
  assert.deepEqual(validate({ tests: [{ ...none, status: "resolved", fixed: "abc123" }] }), []);
  assert.equal(addDays("2026-10-30", 7), "2026-11-06");
  assert.equal(addDays("2026-12-28", 7), "2027-01-04", "across a year end");
});

test("expiry: the expiry day itself still counts; the day after is expired; a resolved entry never is", () => {
  const e = { status: "open", expires: "2026-11-06" };
  assert.equal(isExpired(e, "2026-11-06"), false);
  assert.equal(isExpired(e, "2026-11-07"), true);
  assert.equal(isExpired({ ...e, status: "resolved" }, "2030-01-01"), false);
  assert.deepEqual(expiredEntries([e, { status: "open", expires: "2026-12-01" }], "2026-11-07"), [e]);
});

test("expiry: an expired entry is not planned for a retry; its failure is real and named expired", () => {
  const live = { kind: "cargo", name: "m::live", status: "open", expires: "2026-11-06" };
  const dead = { kind: "cargo", name: "m::dead", status: "open", expires: "2026-11-01" };
  const plan = retryPlan([{ name: "m::live" }, { name: "m::dead" }], [live, dead], "cargo", "2026-11-03");
  assert.deepEqual(plan.retry, [live]);
  assert.deepEqual(plan.expired, [dead]);
  assert.deepEqual(plan.real, []);
  assert.deepEqual(retryPlan([{ name: "m::dead" }], [live, dead], "cargo", "2026-10-31").retry, [dead], "not yet expired: retried");
});

test("only open entries are retried; a malformed list throws rather than hiding a failure", () => {
  const root = path.join(tmp, "list");
  fs.mkdirSync(path.join(root, "scripts"), { recursive: true });
  const e = { kind: "node", file: "a.test.mjs", name: "n", reason: "r", owner: "o", date: "2026-10-30", expires: "2026-11-06" };
  fs.writeFileSync(path.join(root, "scripts/flaky.json"), JSON.stringify({ tests: [{ ...e, status: "open" }, { ...e, name: "m", status: "resolved", fixed: "abc" }] }));
  assert.deepEqual(openEntries(root).map((x) => x.name), ["n"]);
  fs.writeFileSync(path.join(root, "scripts/flaky.json"), JSON.stringify({ tests: [{ ...e, status: "maybe" }] }));
  assert.throws(() => openEntries(root), /status is open or resolved/);
  assert.deepEqual(openEntries(path.join(tmp, "nowhere")), [], "no list: nothing is retried");
});

test("failures are read from node's summary, with file and full name", () => {
  const log = "✔ fine (1ms)\n✖ failing tests:\n\ntest at tests\\flows\\w7chat.e2e.test.mjs:335:1\n✖ card actions: a link opens (374.8662ms)\n  AssertionError [ERR_ASSERTION]: x\n\ntest at tests/flows/ctl.e2e.test.mjs:67:1\n✖ set up with an agent: it survives a reload (2s)\n";
  assert.deepEqual(failedNodeTests(log), [{ file: "tests/flows/w7chat.e2e.test.mjs", name: "card actions: a link opens" }, { file: "tests/flows/ctl.e2e.test.mjs", name: "set up with an agent: it survives a reload" }]);
  assert.deepEqual(failedNodeTests("✖ something broke\nℹ fail 1\n"), [], "no summary: nothing can be named");
});

test("retry plan: listed failures are retried, anything else is real", () => {
  const entries = [{ kind: "node", file: "a.e2e.test.mjs", name: "flips" }, { kind: "cargo", name: "m::t" }];
  assert.deepEqual(retryPlan([{ file: "a.e2e.test.mjs", name: "flips" }], entries, "node"), { retry: [entries[0]], real: [], expired: [] });
  assert.deepEqual(retryPlan([{ file: "b.e2e.test.mjs", name: "flips" }], entries, "node").real.length, 1, "same name in another file is not listed");
  assert.deepEqual(retryPlan([{ name: "m::t" }, { name: "m::u" }], entries, "cargo"), { retry: [entries[1]], real: [{ name: "m::u" }], expired: [] });
  assert.ok(new RegExp(namePattern("a (b): c; d? [e]")).test("a (b): c; d? [e]"));
  assert.equal(new RegExp(namePattern("a (b)")).test("a (b) and more"), false, "the pattern is the exact name");
});

// The runner itself: a real `node --test` step on planted files, retried by verify.mjs's retryFlaky.
const plant = (name, body) => { const f = path.join(tmp, name); fs.writeFileSync(f, `import test from "node:test";\nimport fs from "node:fs";\n${body}\n`); return f; };
async function runner() {
  process.env.VERIFY_REPORTS = path.join(tmp, "reports");
  const { Run, retryFlaky } = await import("./verify.mjs");
  return { Run, retryFlaky };
}
// A nested node --test inherits NODE_TEST_CONTEXT and reports to this run instead of failing: the planted runs drop it.
const fresh = (r) => { delete r.env.NODE_TEST_CONTEXT; return r; };
const rel = (f) => path.relative(ROOT, f).replaceAll("\\", "/");
const entry = (file, name) => ({ kind: "node", file: rel(file), name, reason: "planted", owner: "test", date: "2026-10-30", expires: "9999-12-31", status: "open" });

test("a listed test that fails once and then passes: retried once, the step passes, the report says flaky", async () => {
  const state = path.join(tmp, "flip.state");
  const f = plant("flip.test.mjs", `test("flips", () => { const seen = fs.existsSync(${JSON.stringify(state)}); fs.writeFileSync(${JSON.stringify(state)}, "x"); if (!seen) throw new Error("first run fails"); });\ntest("steady", () => {});`);
  const { Run, retryFlaky } = await runner();
  const r = fresh(new Run("touched", {}));
  const s = await r.run1("planted", process.execPath, ["--test", f], { cwd: tmp });
  assert.equal(s.ok, false, "the first run fails");
  await retryFlaky(r, s, "node", tmp, [entry(f, "flips")]);
  assert.equal(s.ok, true);
  assert.deepEqual(s.flaky.map((e) => e.name), ["flips"]);
  assert.equal(r.steps.length, 2, "one retry step, no more");
  assert.match(r.steps[1].name, /retry once/);
  assert.deepEqual(r.flaky.map((e) => e.name), ["flips"]);
});

test("a listed test that fails twice fails; an unlisted failure is never retried; a step with no named failure is never retried", async () => {
  const f = plant("always.test.mjs", `test("always", () => { throw new Error("broken"); });`);
  const { Run, retryFlaky } = await runner();
  const r = fresh(new Run("touched", {}));
  const s = await r.run1("planted", process.execPath, ["--test", f], { cwd: tmp });
  await retryFlaky(r, s, "node", tmp, [entry(f, "always")]);
  assert.equal(s.ok, false, "failed on the retry too: a real failure");
  assert.equal(r.steps.length, 2);
  assert.equal(r.steps[1].ok, false, "the retry's own log is kept as a failed step");

  const r2 = fresh(new Run("touched", {}));
  const s2 = await r2.run1("planted", process.execPath, ["--test", f], { cwd: tmp });
  await retryFlaky(r2, s2, "node", tmp, [entry(f, "something else")]);
  assert.equal(s2.ok, false); assert.equal(r2.steps.length, 1, "not listed: no retry");

  const crash = plant("crash.test.mjs", `throw new Error("the file does not load");`);
  const r3 = fresh(new Run("touched", {}));
  const s3 = await r3.run1("planted", process.execPath, ["--test", crash], { cwd: tmp });
  await retryFlaky(r3, s3, "node", tmp, [entry(crash, "crash.test.mjs")]);
  assert.equal(s3.ok, false); assert.equal(r3.steps.length, 1, "a file that does not load is not a listed test failure");
});

test("an expired listed test is not retried: the step stays failed and the report says 'expired flaky: fix or renew with a reason'", async () => {
  const state = path.join(tmp, "expired.state");
  const f = plant("expired.test.mjs", `test("flips", () => { const seen = fs.existsSync(${JSON.stringify(state)}); fs.writeFileSync(${JSON.stringify(state)}, "x"); if (!seen) throw new Error("first run fails"); });`);
  const { Run, retryFlaky } = await runner();
  const lapsed = { ...entry(f, "flips"), date: "2026-10-01", expires: "2026-10-08" };
  const r = fresh(new Run("touched", {}));
  const s = await r.run1("planted", process.execPath, ["--test", f], { cwd: tmp });
  await retryFlaky(r, s, "node", tmp, [lapsed], "2026-10-31");
  assert.equal(s.ok, false, "it would pass on a retry; expiry stops the retry");
  assert.equal(r.steps.length, 1, "no retry step");
  assert.match(s.why, /expired flaky: flips: fix or renew with a reason/);
  assert.ok(s.facts.some((x) => /expired flaky: flips.*fix or renew with a reason/.test(x)));
  assert.equal(fs.existsSync(state), true); fs.rmSync(state);
  // Positive control: the same entry before its expiry is retried and passes.
  const r2 = fresh(new Run("touched", {}));
  const s2 = await r2.run1("planted", process.execPath, ["--test", f], { cwd: tmp });
  await retryFlaky(r2, s2, "node", tmp, [lapsed], "2026-10-08");
  assert.equal(s2.ok, true); assert.equal(r2.steps.length, 2);
});
