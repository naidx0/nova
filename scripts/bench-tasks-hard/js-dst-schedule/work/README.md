# schedule

`dailyAt(startDate, time, timeZone, count)` in schedule.js returns `count` instants as ISO-8601 UTC strings
(`YYYY-MM-DDTHH:MM:SS.sssZ`), one per calendar day starting on `startDate` (a `YYYY-MM-DD` string), each at the local
wall-clock `time` (`HH:MM`) in the IANA `timeZone`.

Rules:

- The wall-clock time is what a person in that zone sees on their clock, every day, also across daylight-saving changes.
- When the clocks go forward and the wall-clock time does not exist that day, move it forward by the length of the gap
  (02:30 on a spring-forward day in New York becomes 03:30).
- When the clocks go back and the wall-clock time happens twice, use the first (earlier) instant.
- Calendar days follow the zone's calendar, including leap days.

Node's `Intl.DateTimeFormat` is the only time-zone source available; there are no dependencies.

Run `node --test` for the tests.
