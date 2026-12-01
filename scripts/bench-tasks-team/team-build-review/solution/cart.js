"use strict";
const { roundCents } = require("./money.js");

/** The basket's total in dollars (SPEC.md). */
function total(items, coupon) {
  let subtotal = 0;
  for (const { price, qty } of items) {
    if (!Number.isInteger(qty) || qty < 1) throw new RangeError(`qty must be a whole number of 1 or more, not ${qty}`);
    subtotal += price * qty;
  }
  if (coupon) {
    const { percent } = coupon;
    if (!(percent >= 0 && percent <= 100)) throw new RangeError(`percent must be 0 to 100, not ${percent}`);
    subtotal = (subtotal * (100 - percent)) / 100;
  }
  return roundCents(subtotal);
}

module.exports = { total, roundCents };
