import assert from "node:assert/strict"
import test from "node:test"

globalThis.devicePixelRatio = 2
const {atwork, later} = await import("../web/signs.mjs")

// All cells that are drawn at this second: where the first corner lies, how many corners, and how bright.
function drawn(t, kind, calm) {
    const cells = [], one = {clearRect() {}, beginPath() { cells.push({light: one.globalAlpha, corners: 0, round: false}) }, fill() {}, arc() { cells.at(-1).round = true }, lineTo(x, y) {
        const it = cells.at(-1)
        if (!it.corners++) it.at = [x, y].map(v => v.toFixed(3)).join()
    }}
    atwork({style: {}, getContext: () => one}, t, kind, 14, [245, 245, 245], calm)
    return cells
}

test("in the list of the phone the cells stand and a light goes round them, as in the window", () => {
    const all = Array.from({length: 50}, (_, n) => drawn(n / 40, "ring"))
    assert.ok(all.every(it => it.length === 7 && it.every(cell => cell.corners === 6 && !cell.round)), "seven cells")
    assert.ok(all.every(it => it.every((cell, i) => cell.at === all[0][i].at)), "they stay where they are")
    const first = all.map(it => it.slice(0, 6).reduce((best, cell, i, six) => cell.light > six[best].light ? i : best, 0))
    assert.deepEqual(first.filter((it, n) => it !== first[n - 1]).slice(0, 6), [0, 1, 2, 3, 4, 5], "one after the other")
    const leap = Math.max(...all.map((it, n) => Math.max(...it.map((cell, i) => Math.abs(cell.light - all[(n + 1) % 50][i].light)))))
    assert.ok(leap < .15, `without a leap, also from the last to the first: ${leap}`)
})

test("one that waits stands still", () => {
    assert.deepEqual(drawn(0, "waits"), drawn(.7, "waits"))
})

test("with less motion the light stays in its place and gets brighter and darker, eight times a second", t => {
    t.mock.timers.enable({apis: ["setTimeout"]})
    let came = 0
    globalThis.requestAnimationFrame = () => assert.fail("it asks for each picture of the screen")
    later(() => came++, true)
    t.mock.timers.tick(124)
    assert.equal(came, 0)
    t.mock.timers.tick(1)
    assert.equal(came, 1)

    const all = Array.from({length: 21}, (_, n) => drawn(n / 8, "ring", true)), first = all.map(it => it[0].light)
    assert.ok(all.every((it, n) => it.every((cell, i) => cell.at === all[0][i].at && Math.abs(cell.light / first[n] - all[0][i].light / first[0]) < 1e-9)), "the light stays with its cells")
    const [least, most] = [Math.min(...first), Math.max(...first)]
    assert.ok(Math.abs(least / most - .5) < .02, `it goes down to half and comes back: ${least} of ${most}`)
    assert.ok(Math.max(...first.slice(1).map((it, n) => Math.abs(it - first[n]) / most)) < .15, "softly")
    assert.deepEqual(drawn(0, "waits", true), drawn(1.2, "waits", true), "and one that waits is still")
})
