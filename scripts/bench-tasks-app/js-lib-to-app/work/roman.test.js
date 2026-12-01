import test from "node:test";
import assert from "node:assert/strict";
import { toRoman, fromRoman, isRoman } from "./roman.js";

test("toRoman: single letters and the subtractive pairs", () => {
  assert.equal(toRoman(1), "I");
  assert.equal(toRoman(4), "IV");
  assert.equal(toRoman(9), "IX");
  assert.equal(toRoman(40), "XL");
  assert.equal(toRoman(90), "XC");
  assert.equal(toRoman(400), "CD");
  assert.equal(toRoman(900), "CM");
});

test("toRoman: whole numbers", () => {
  assert.equal(toRoman(14), "XIV");
  assert.equal(toRoman(1994), "MCMXCIV");
  assert.equal(toRoman(2024), "MMXXIV");
  assert.equal(toRoman(3888), "MMMDCCCLXXXVIII");
  assert.equal(toRoman(3999), "MMMCMXCIX");
});

test("toRoman: rejects what it cannot write", () => {
  assert.throws(() => toRoman(0), RangeError);
  assert.throws(() => toRoman(4000), RangeError);
  assert.throws(() => toRoman(-3), RangeError);
  assert.throws(() => toRoman(2.5), RangeError);
  assert.throws(() => toRoman("12"), TypeError);
  assert.throws(() => toRoman(NaN), TypeError);
});

test("fromRoman: reads standard numerals in any case", () => {
  assert.equal(fromRoman("I"), 1);
  assert.equal(fromRoman("MCMXCIV"), 1994);
  assert.equal(fromRoman("mmxxiv"), 2024);
  assert.equal(fromRoman("  XLII "), 42);
  assert.equal(fromRoman("MMMCMXCIX"), 3999);
});

test("fromRoman: rejects everything that is not standard form", () => {
  for (const bad of ["", "   ", "IIII", "VX", "IC", "MMMM", "IXI", "ABC", "XM", "VV"]) {
    assert.throws(() => fromRoman(bad), SyntaxError, bad);
  }
  assert.throws(() => fromRoman(12), TypeError);
});

test("isRoman never throws", () => {
  assert.equal(isRoman("XIV"), true);
  assert.equal(isRoman("IIII"), false);
  assert.equal(isRoman(""), false);
  assert.equal(isRoman(null), false);
});

test("round trip: every number from 1 to 3999", () => {
  for (let n = 1; n <= 3999; n++) assert.equal(fromRoman(toRoman(n)), n);
});
