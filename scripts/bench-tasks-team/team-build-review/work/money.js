"use strict";

/** Dollars rounded to whole cents, half up (SPEC.md). */
function roundCents(x) {
  return Math.round(x * 100) / 100;
}

module.exports = { roundCents };
