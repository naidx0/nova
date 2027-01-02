import {readFileSync} from "node:fs"
import {test} from "node:test"
import assert from "node:assert/strict"

// The kit as a phone has it, but for the drawings that only a build makes.
const node = (tag, firstChild) => ({tag, firstChild, all:[], dataset:{}, style:{}, append(...all) { this.all.push(...all) }})
Object.assign(globalThis, {
    matchMedia:() => ({matches:false}), IntersectionObserver:class { observe() {} unobserve() {} },
    document:{addEventListener() {}, querySelectorAll:() => [], getElementById:() => node("dialog", node("div", node("div"))), createElement:tag => node(tag)},
})
const dots = "data:text/javascript,export const CELL = '', ICONS = {}, INKS = {}, WHO = [], mark = {}"
const words = readFileSync(new URL("../web/kit.mjs", import.meta.url), "utf8")
    .replace(/from "\.\/(\w+)\.mjs"/g, (_, name) => `from "${name === "dots" ? dots : new URL(`../web/${name}.mjs`, import.meta.url)}"`)
const {asleep, clock} = await import("data:text/javascript;base64," + Buffer.from(words).toString("base64"))

test("the sign of a computer says whether it is away or only does not answer, and goes on saying it", () => {
    const studio = {nick:"Studio", made:"mac", seen:Date.now() - 5 * 60_000 - 1_000}
    const [away, silent] = [asleep(studio), asleep({...studio, silent:true})]
    const says = is => `Studio ${is}, last seen 5 min ago. Messages send when it's back online`
    assert.deepEqual([away, silent].map(it => it.ariaLabel), [says("is offline"), says("isn't responding")])
    clock(silent, Date.now() + 60_000)
    assert.equal(silent.ariaLabel, says("isn't responding").replace("5 min", "6 min"))
    // The small moon is drawn for the one that is away.
    assert.deepEqual([away, silent].map(it => it.all[0].className), ["gone-is", "gone-is silent"])
})
