// Whole days between two ISO dates (UTC).
export function daysBetween(a, b) {
  const ms = Date.parse(b) - Date.parse(a);
  return Math.round(ms / 86400000) + 1;
}
