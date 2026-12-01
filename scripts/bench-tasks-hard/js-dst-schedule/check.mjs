import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// Shipped tests unchanged and green, then the README's rules on other zones, the gap, the repeat, a leap day and a
// year boundary. Expected instants are fixed by the IANA rules of each zone.
const shipped = fs.readFileSync(new URL("./work/schedule.test.js", import.meta.url), "utf8");
assert.equal(fs.readFileSync(path.join(process.cwd(), "schedule.test.js"), "utf8"), shipped, "schedule.test.js was changed");
const { NODE_TEST_CONTEXT, ...env } = process.env;
const r = spawnSync(process.execPath, ["--test", "schedule.test.js"], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
const { dailyAt } = createRequire(path.join(process.cwd(), "x.js"))("./schedule.js");
const eq = (args, want) => assert.deepEqual(dailyAt(...args), want, JSON.stringify(args));
eq(["2026-10-24", "08:00", "Europe/London", 3], ["2026-10-24T07:00:00.000Z", "2026-10-25T08:00:00.000Z", "2026-10-26T08:00:00.000Z"]);
eq(["2026-10-03", "07:00", "Australia/Sydney", 3], ["2026-10-02T21:00:00.000Z", "2026-10-03T20:00:00.000Z", "2026-10-04T20:00:00.000Z"]);
eq(["2026-03-08", "02:30", "America/New_York", 1], ["2026-03-08T07:30:00.000Z"]);
eq(["2026-03-29", "02:30", "Europe/Berlin", 1], ["2026-03-29T01:30:00.000Z"]);
eq(["2026-11-01", "01:30", "America/New_York", 2], ["2026-11-01T05:30:00.000Z", "2026-11-02T06:30:00.000Z"]);
eq(["2028-02-28", "12:00", "Asia/Kolkata", 3], ["2028-02-28T06:30:00.000Z", "2028-02-29T06:30:00.000Z", "2028-03-01T06:30:00.000Z"]);
eq(["2026-12-31", "23:30", "Pacific/Auckland", 2], ["2026-12-31T10:30:00.000Z", "2027-01-01T10:30:00.000Z"]);
eq(["2027-03-13", "09:00", "America/New_York", 3], ["2027-03-13T14:00:00.000Z", "2027-03-14T13:00:00.000Z", "2027-03-15T13:00:00.000Z"]);
eq(["2026-02-02", "09:00", "America/New_York", 0], []);
// A long run never drifts: the local wall clock reads the same every day of the year.
const year = dailyAt("2026-01-01", "06:45", "America/Los_Angeles", 365);
assert.equal(year.length, 365);
const fmt = new Intl.DateTimeFormat("en-US", { timeZone: "America/Los_Angeles", hourCycle: "h23", hour: "2-digit", minute: "2-digit" });
for (const iso of year) assert.equal(fmt.format(new Date(iso)), "06:45", iso);
assert.equal(new Set(year.map((iso) => iso.slice(0, 10))).size, 365, "one instant per calendar day");
console.log("ok");
