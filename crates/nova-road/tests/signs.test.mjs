import assert from "node:assert/strict"
import test from "node:test"

globalThis.devicePixelRatio = 2
const {atwork} = await import("../web/signs.mjs")

// All cells that are drawn at this second: where the first corner lies, how many corners, and how bright.
function drawn(t, kind) {
    const cells = [], one = {clearRect() {}, beginPath() { cells.push({light: one.globalAlpha, corners: 0, round: false}) }, fill() {}, arc() { cells.at(-1).round = true }, lineTo(x, y) {
        const it = cells.at(-1)
        if (!it.corners++) it.at = [x, y].map(v => v.toFixed(3)).join()
    }}
    atwork({style: {}, getContext: () => one}, t, kind, 14, [245, 245, 245])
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
