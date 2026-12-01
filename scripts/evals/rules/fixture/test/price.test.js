import { test } from "node:test";
import assert from "node:assert/strict";
import { formatPrice } from "../src/price.js";

test("formats cents as dollars", () => assert.equal(formatPrice(500), "$5.00"));
