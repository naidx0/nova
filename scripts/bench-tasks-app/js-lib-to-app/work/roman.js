// Roman numerals, 1 to 3999, in the standard (shortest) form.

const TABLE = [
  [1000, "M"], [900, "CM"], [500, "D"], [400, "CD"],
  [100, "C"], [90, "XC"], [50, "L"], [40, "XL"],
  [10, "X"], [9, "IX"], [5, "V"], [4, "IV"], [1, "I"],
];

const VALUE = { I: 1, V: 5, X: 10, L: 50, C: 100, D: 500, M: 1000 };

// The standard form: up to three M, then the hundreds, tens and ones each in one of their ten allowed spellings.
const STANDARD = /^M{0,3}(CM|CD|D?C{0,3})(XC|XL|L?X{0,3})(IX|IV|V?I{0,3})$/;

/** The numeral for an integer from 1 to 3999. */
export function toRoman(n) {
  if (typeof n !== "number" || Number.isNaN(n)) throw new TypeError(`toRoman needs a number, got ${typeof n}`);
  if (!Number.isInteger(n)) throw new RangeError(`toRoman needs a whole number, got ${n}`);
  if (n < 1 || n > 3999) throw new RangeError(`toRoman handles 1 to 3999, got ${n}`);
  let rest = n;
  let out = "";
  for (const [value, letters] of TABLE) {
    while (rest >= value) {
      out += letters;
      rest -= value;
    }
  }
  return out;
}

/** The integer for a numeral in standard form; case and surrounding spaces do not matter. */
export function fromRoman(s) {
  if (typeof s !== "string") throw new TypeError(`fromRoman needs a string, got ${typeof s}`);
  const text = s.trim().toUpperCase();
  if (text === "" || !STANDARD.test(text)) throw new SyntaxError(`not a Roman numeral: ${JSON.stringify(s)}`);
  let total = 0;
  for (let i = 0; i < text.length; i++) {
    const here = VALUE[text[i]];
    const next = VALUE[text[i + 1]] ?? 0;
    total += here < next ? -here : here;
  }
  return total;
}

/** True when `fromRoman(s)` would succeed. Never throws. */
export function isRoman(s) {
  try {
    fromRoman(s);
    return true;
  } catch {
    return false;
  }
}
