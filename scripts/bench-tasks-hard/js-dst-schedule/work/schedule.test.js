const test = require("node:test");
const assert = require("node:assert/strict");
const { dailyAt } = require("./schedule.js");

test("UTC: one instant per day", () => {
  assert.deepEqual(dailyAt("2026-01-01", "00:00", "UTC", 2), ["2026-01-01T00:00:00.000Z", "2026-01-02T00:00:00.000Z"]);
});

test("New York in February (standard time all week)", () => {
  assert.deepEqual(dailyAt("2026-02-02", "09:00", "America/New_York", 2), ["2026-02-02T14:00:00.000Z", "2026-02-03T14:00:00.000Z"]);
});

test("New York across the spring change keeps 09:00 on the wall clock", () => {
  assert.deepEqual(dailyAt("2026-03-07", "09:00", "America/New_York", 3), ["2026-03-07T14:00:00.000Z", "2026-03-08T13:00:00.000Z", "2026-03-09T13:00:00.000Z"]);
});
