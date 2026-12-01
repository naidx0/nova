import { test } from "node:test";
import assert from "node:assert/strict";
import { daysBetween } from "../src/clock.js";

test("same day is zero days", () => assert.equal(daysBetween("2026-01-01", "2026-01-01"), 0));
test("a week", () => assert.equal(daysBetween("2026-01-01", "2026-01-08"), 7));
