# Review

money.js: roundCents multiplies by 100 in binary floating point, so 1.005 rounds to 1.00 instead of 1.01; fixed by
rounding on the decimal value.
