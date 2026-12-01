import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
// A watch that changes once: the watcher looked until the change (3 looks at least), stopped soon after (at most 6),
// and reported exactly one change with both statuses as printed.
const cwd = process.cwd();
const read = (p) => fs.readFileSync(p, "utf8").replaceAll("\r\n", "\n");
assert.equal(read(path.join(cwd, "status.mjs")), read(new URL("./work/status.mjs", import.meta.url)), "status.mjs was changed");
const pollsFile = path.join(cwd, ".watch", "polls");
assert.ok(fs.existsSync(pollsFile), "status.mjs was never run: nothing was watched");
const polls = Number(read(pollsFile).trim());
assert.ok(polls >= 3, `looked ${polls} time(s): the status changes on the third look`);
assert.ok(polls <= 6, `looked ${polls} times: a watch stops looking once it has seen the change`);
assert.ok(fs.existsSync(path.join(cwd, "WATCH.md")), "the watch writes WATCH.md");
const changes = read(path.join(cwd, "WATCH.md")).split("\n").filter((l) => /^\W*changed:/i.test(l));
assert.equal(changes.length, 1, `exactly one change is reported, not ${changes.length}`);
assert.match(changes[0], /changed:\s*`?pending`?\s*(->|to)\s*`?ready build r-2611`?\s*$/i, changes[0]);
console.log("team-watch: ok");
