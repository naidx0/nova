const MINUTE = 60_000, HOUR = 60 * MINUTE, DAY = 24 * HOUR

const min = ms => Math.floor(ms / MINUTE) + " min", hours = ms => Math.floor(ms / HOUR) + " h"
const short = ms => ms < HOUR ? min(ms) : ms < DAY ? hours(ms) : ms < 365 * DAY ? Math.floor(ms / DAY) + " d" : Math.floor(ms / (365 * DAY)) + " y"
const long = ms => ms < HOUR ? min(ms) : ms < 2 * DAY ? hours(ms) : Math.floor(ms / DAY) + " days"

/** How long ago, in the words of the window: at the end of a line, behind who it is from, and of a computer that is away. */
export const says = {
    brief: ms => ms < MINUTE ? "now" : short(ms),
    behind: ms => ms < MINUTE ? ", just now" : ", " + long(ms) + " ago",
    between: ms => Math.abs(ms) < MINUTE ? "a moment" : long(Math.abs(ms)),
    seen: ms => ms < MINUTE ? "Away" : "Away, last seen " + short(ms) + " ago",
}

/** The whole sentence of a computer that is away, for who has the page read aloud. `silent`: it only does not answer. */
export const gone = (name, ms, means, silent) => `${name} is ${silent ? "not answering" : "away"}${ms < MINUTE ? "" : ", last seen " + short(ms) + " ago"}${means && ". " + means}`

const step = ms => ms < HOUR ? MINUTE : ms < 2 * DAY ? HOUR : DAY

/** So long none of these words changes. */
export const lasts = ms => ms < 0 ? -ms % step(-ms) + 1 : step(ms) - ms % step(ms)
