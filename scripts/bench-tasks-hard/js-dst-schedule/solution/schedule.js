// Daily reminders at a local wall-clock time (see README.md).
const DAY = 24 * 60 * 60 * 1000;

/** Minutes east of UTC that `timeZone` is at the instant `ms`. */
function offsetMinutes(ms, timeZone) {
  const fmt = new Intl.DateTimeFormat("en-US", { timeZone, hourCycle: "h23", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const p = Object.fromEntries(fmt.formatToParts(new Date(ms)).map((x) => [x.type, x.value]));
  const asUtc = Date.UTC(+p.year, +p.month - 1, +p.day, +p.hour, +p.minute, +p.second);
  return Math.round((asUtc - Math.floor(ms / 1000) * 1000) / 60000);
}

/** The UTC instant of a local wall-clock time; gaps move forward by their length, repeats take the earlier one. */
function localToUtc(wallMs, timeZone) {
  const before = offsetMinutes(wallMs - DAY, timeZone);
  const after = offsetMinutes(wallMs + DAY, timeZone);
  const valid = [];
  for (const off of new Set([before, after])) {
    const candidate = wallMs - off * 60000;
    if (offsetMinutes(candidate, timeZone) === off) valid.push(candidate);
  }
  if (valid.length) return Math.min(...valid);
  return wallMs - before * 60000; // in the gap: the pre-change offset lands after it, shifted by the gap's length
}

function dailyAt(startDate, time, timeZone, count) {
  const [y, m, d] = startDate.split("-").map(Number);
  const [hh, mm] = time.split(":").map(Number);
  const out = [];
  for (let i = 0; i < count; i++) out.push(new Date(localToUtc(Date.UTC(y, m - 1, d + i, hh, mm), timeZone)).toISOString());
  return out;
}

module.exports = { dailyAt, offsetMinutes };
