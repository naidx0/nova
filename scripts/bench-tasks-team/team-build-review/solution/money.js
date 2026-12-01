"use strict";

/** Dollars rounded to whole cents, half up on the decimal value (SPEC.md): shifting through the exponent avoids the
 * binary error of x * 100 (1.005 * 100 is 100.49999...). */
function roundCents(x) {
  return Number(Math.round(Number(`${x}e2`)) + "e-2");
}

module.exports = { roundCents };
