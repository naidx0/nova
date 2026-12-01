// Daily reminders at a local wall-clock time (see README.md).
const DAY = 24 * 60 * 60 * 1000;

/** Minutes east of UTC that `timeZone` is at the instant `ms`. */
function offsetMinutes(ms, timeZone) {
  const fmt = new Intl.DateTimeFormat("en-US", { timeZone, hourCycle: "h23", year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const p = Object.fromEntries(fmt.formatToParts(new Date(ms)).map((x) => [x.type, x.value]));
  const asUtc = Date.UTC(+p.year, +p.month - 1, +p.day, +p.hour, +p.minute, +p.second);
  return Math.round((asUtc - Math.floor(ms / 1000) * 1000) / 60000);
}

function dailyAt(startDate, time, timeZone, count) {
  const [y, m, d] = startDate.split("-").map(Number);
  const [hh, mm] = time.split(":").map(Number);
  const wall = Date.UTC(y, m - 1, d, hh, mm);
  const first = wall - offsetMinutes(wall, timeZone) * 60000;
  const out = [];
  for (let i = 0; i < count; i++) out.push(new Date(first + i * DAY).toISOString());
  return out;
}

module.exports = { dailyAt, offsetMinutes };
