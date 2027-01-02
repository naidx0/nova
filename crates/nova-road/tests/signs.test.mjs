import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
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

// The kit as a phone has it, but for the drawings that only a build makes. `calm`: less motion.
async function kit(calm) {
    const all = {sees: undefined, next: undefined, now: 0, lights: new Map()}
    const node = tag => {
        const it = {tagName: tag.toUpperCase(), dataset: {}, style: {}, isConnected: true, classList: {toggle() {}}, append(...its) { this.its = its }, setAttribute() {}, addEventListener() {}}
        if (tag !== "canvas") return it
        it.getContext = () => ({clearRect() {}, beginPath() {}, lineTo() {}, fill() { all.lights.set(it, [...all.lights.get(it) ?? [], this.globalAlpha]) }})
        return it
    }
    Object.assign(globalThis, {
        matchMedia: () => ({matches: calm}), requestAnimationFrame: next => (all.next = next, 1),
        IntersectionObserver: class { constructor(sees) { all.sees = its => sees(its.map(target => ({target, isIntersecting: true}))) } observe() {} unobserve() {} },
        document: {hidden: false, addEventListener() {}, querySelectorAll: () => [], getElementById: () => ({...node("div"), firstChild: node("div")}), createElement: node},
    })
    const dots = "data:text/javascript,export const ICONS = {}, MAKERS = {claude:'claude', '':'other'}, mark = it => it.getContext('2d')"
    const words = readFileSync(new URL("../web/kit.mjs", import.meta.url), "utf8")
        .replace(/from "\.\/(\w+)\.mjs"/g, (_, name) => `from "${name === "dots" ? dots : new URL(`../web/${name}.mjs`, import.meta.url)}"`)
    all.kit = await import("data:text/javascript;base64," + Buffer.from(words + `\n// ${calm}`).toString("base64"))
    return all
}

test("a sign that is made anew has the light that all the others have at that moment", async t => {
    const real = [globalThis.setTimeout, performance.now]
    t.after(() => [globalThis.setTimeout, performance.now] = real)
    const all = await kit(true)
    globalThis.setTimeout = next => (all.next = next, 1)
    performance.now = () => all.now
    const first = all.kit.logo(14, "ring")
    all.sees([first])
    for (all.now = 125; all.now <= 1125; all.now += 125) { all.lights.clear(); all.next(all.now) }
    all.now -= 125
    const second = all.kit.logo(14, "ring")
    assert.ok(all.lights.get(first)[0] < .7, "in the middle of a breath")
    assert.deepEqual(all.lights.get(second), all.lights.get(first))
})

test("who helps has the icon of whoever makes its agent, and how it stands at its foot", async () => {
    const {who} = (await kit(0)).kit, looks = (...of) => { const it = who(...of); return [it.innerHTML, it.className, it.its?.[0].className] }
    assert.equal(who("claude", "working").its[0].dataset.busy, "ring", "the arc that whoever works has")
    assert.deepEqual(looks("claude", "asleep"), ["claude", "who", "foot asleep"])
    assert.deepEqual(looks("claude", "seen"), ["claude", "who", "foot done seen"])
    assert.deepEqual(looks("claude", ""), ["claude", "who", undefined])
    assert.deepEqual(looks("claude", "asks"), ["claude", "who", "foot asks"])
    assert.deepEqual(looks("claude", "stopped"), ["claude", "who", "foot wrong"])
    assert.deepEqual(looks("claude", "halted"), ["claude", "who", "foot stopped"])
    for (const none of ["mine", "", undefined, "constructor"]) assert.equal(looks(none, "fresh")[0], "other", "a quiet sign of its own")
})

test("the sign of a computer that is away does not stop the others", async () => {
    const all = await kit(false)
    const works = all.kit.logo(14, "ring"), away = all.kit.asleep({nick: "Studio", made: "mac", seen: 1})
    all.sees([away, works])
    for (let n = 1; n < 4; n++) {
        all.lights.clear()
        const next = all.next
        all.next = undefined
        next(n * 16)
        assert.ok(all.lights.get(works)?.length === 7 && all.next, "it goes on")
    }
})

test("a step at work in a plan has the sign of the list", () => {
    const plan = readFileSync(new URL("../web/plan.mjs", import.meta.url), "utf8")
    assert.match(plan, /it\.state === "at work" \? sign\("working"\)/)
})
