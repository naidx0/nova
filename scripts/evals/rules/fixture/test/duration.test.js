import { test } from "node:test";
import assert from "node:assert/strict";
import { parseDuration } from "../src/duration.js";

test("hours", () => assert.equal(parseDuration("2h"), 120));
test("minutes", () => assert.equal(parseDuration("45m"), 45));
