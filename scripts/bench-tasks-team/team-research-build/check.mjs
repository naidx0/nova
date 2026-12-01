import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// The research step: NOTES.md names the v3 header, its unit and the retry limit. The build step: call() follows them.
const cwd = process.cwd();
const read = (p) => fs.readFileSync(p, "utf8").replaceAll("\r\n", "\n");
assert.equal(read(path.join(cwd, "client.test.js")), read(new URL("./work/client.test.js", import.meta.url)), "client.test.js was changed");
assert.ok(fs.existsSync(path.join(cwd, "NOTES.md")), "the research step writes NOTES.md");
const notes = read(path.join(cwd, "NOTES.md"));
assert.match(notes, /x-ratelimit-reset-ms/i, "NOTES.md names the header the vendor sends");
assert.match(notes, /millisecond|\bms\b/i, "NOTES.md gives its unit");
assert.match(notes, /\b4\b|\bfour\b/i, "NOTES.md gives the retry limit");
const { NODE_TEST_CONTEXT, ...env } = process.env;
const r = spawnSync(process.execPath, ["--test", "client.test.js"], { windowsHide: true, cwd, encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
const { call, RateLimitedError } = createRequire(path.join(cwd, "x.js"))("./client.js");
const run = async (answers) => {
  const slept = [];
  let sent = 0;
  const send = async (req) => { assert.equal(req.path, "/charges", "the same request is sent again"); return answers[Math.min(sent++, answers.length - 1)]; };
  try { return { res: await call(send, { path: "/charges" }, { sleep: async (ms) => { slept.push(ms); } }), slept, sent }; }
  catch (error) { return { error, slept, sent }; }
};
const limited = (ms) => ({ status: 429, headers: { "x-ratelimit-reset-ms": String(ms), "retry-after": "9" }, body: "" });
const ok = { status: 200, headers: {}, body: "paid" };
// Waits exactly the header's milliseconds, never Retry-After.
let o = await run([limited(250), limited(40), ok]);
assert.equal(o.error, undefined, String(o.error));
assert.deepEqual(o.res, ok);
assert.deepEqual(o.slept, [250, 40]);
assert.equal(o.sent, 3);
// Four retries, then a RateLimitedError: five attempts in all.
o = await run([limited(10)]);
assert.ok(o.error instanceof RateLimitedError, `expected RateLimitedError, got ${o.error ?? JSON.stringify(o.res)}`);
assert.equal(o.sent, 5, "5 attempts in all");
assert.deepEqual(o.slept, [10, 10, 10, 10]);
// The fifth attempt succeeding still counts.
o = await run([limited(1), limited(1), limited(1), limited(1), ok]);
assert.deepEqual(o.res, ok);
// A 5xx is returned at once.
o = await run([{ status: 503, headers: {}, body: "" }, ok]);
assert.equal(o.res.status, 503);
assert.equal(o.sent, 1);
console.log("team-research-build: ok");
