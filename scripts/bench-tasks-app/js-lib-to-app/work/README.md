# roman

Roman numerals for JavaScript. Plain ES modules, no dependencies.

```js
import { toRoman, fromRoman, isRoman } from "./roman.js";

toRoman(1994);        // "MCMXCIV"
fromRoman("MMXXIV");  // 2024
isRoman("IIII");      // false
```

## API

- `toRoman(n)` returns the numeral for an integer from 1 to 3999, written the standard way (subtractive pairs
  `IV IX XL XC CD CM`, never more than three of the same letter in a row). Anything else throws a `RangeError`
  (not an integer, or outside 1..3999) or a `TypeError` (not a number).
- `fromRoman(s)` returns the integer for a numeral. Upper and lower case are both accepted and surrounding spaces are
  ignored. Only the standard form is valid: `IIII`, `VX`, `IC` and the empty string throw a `SyntaxError`.
- `isRoman(s)` is `true` when `fromRoman(s)` would succeed and `false` otherwise. It never throws.

Run `node --test` for the tests.
