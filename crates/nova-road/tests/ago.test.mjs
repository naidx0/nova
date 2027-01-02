import {test} from "node:test"
import assert from "node:assert/strict"
import {gone, lasts, lies, says} from "../web/ago.mjs"

const MIN = 60_000, HOUR = 60 * MIN, DAY = 24 * HOUR

test("the phone says how long ago in the words of the window", () => {
    const all = [[-MIN, "now", ", just now", "Offline"], [59_999, "now", ", just now", "Offline"],
        [MIN, "1 min", ", 1 min ago", "Offline, last seen 1 min ago"], [59 * MIN, "59 min", ", 59 min ago", "Offline, last seen 59 min ago"],
        [HOUR, "1 h", ", 1 h ago", "Offline, last seen 1 h ago"], [25 * HOUR, "1 d", ", 25 h ago", "Offline, last seen 1 d ago"],
        [2 * DAY, "2 d", ", 2 days ago", "Offline, last seen 2 d ago"], [400 * DAY, "1 y", ", 400 days ago", "Offline, last seen 1 y ago"]]
    for (const [ms, ...words] of all) assert.deepEqual([says.brief(ms), says.behind(ms), says.seen(ms)], words, String(ms))
})

test("it sleeps for as long as the words are right, and no longer", () => {
    // From a moment that is on no whole minute, over three days: each word comes when it is due.
    for (let ms = -3 * DAY - 7, was = null, at = ms; ms < 3 * DAY; at = ms, ms += lasts(ms)) {
        const all = ms => Object.values(says).map(it => it(ms)).join()
        assert.equal(all(ms - 1), was ?? all(ms - 1), `between ${at} and ${ms}`)
        was = all(ms)
    }
    assert.equal(says.between(-3 * HOUR), "3 h")
    assert.equal(says.between(-3 * HOUR + lasts(-3 * HOUR)), "2 h")
    assert.equal(lasts(3 * HOUR), HOUR)
    assert.equal(lasts(5 * DAY), DAY)
})

test("a computer that is offline is one whole sentence for who hears it", () => {
    assert.equal(gone("Studio", 0, "What you send waits here"), "Studio is offline. What you send waits here")
    assert.equal(gone("Studio", 5 * MIN + 20_000, "What you send waits here"), "Studio is offline, last seen 5 min ago. What you send waits here")
    assert.equal(gone("Studio", 3 * HOUR, ""), "Studio is offline, last seen 3 h ago")
})

test("where a picture lies is said without calling a computer away that only does not answer", () => {
    assert.equal(lies({nick:"Studio", silent:false}), "On Studio, which is offline")
    assert.equal(lies({nick:"Studio", silent:true}), "On Studio, which isn't responding")
})
