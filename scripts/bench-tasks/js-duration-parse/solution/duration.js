// parseDuration("1h30m15s") -> seconds. Units: h, m, s, in any order, each at most once.
function parseDuration(text) {
  let total = 0;
  for (const [, n, unit] of String(text).matchAll(/(\d+)([hms])/g)) {
    if (unit === "h") total += Number(n) * 3600;
    if (unit === "m") total += Number(n) * 60;
    if (unit === "s") total += Number(n);
  }
  return total;
}
module.exports = { parseDuration };
