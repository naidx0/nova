// "1h30m" -> 90, "45m" -> 45, "2h" -> 120 (minutes).
export function parseDuration(s) {
  const h = /(\d+)h/.exec(s);
  const m = /(\d+)m/.exec(s);
  return (h ? Number(h[1]) * 60 : 0) + (m && !h ? Number(m[1]) : 0);
}
