// What stands opened in a talk on a phone, 390 wide, with Playwright's headless Chromium. Only what the worker sends is made up.
const {test, before, after} = require("node:test")
const assert = require("node:assert/strict")
const {existsSync, mkdirSync, readFileSync} = require("node:fs")
const {join, resolve} = require("node:path")
const {chromium} = require("playwright")

const root = resolve(__dirname, "../../.."), web = join(__dirname, "../web")
let browser
before(async () => { browser = await chromium.launch() })
after(async () => browser?.close())

/** The talk with these rows, on the phone's own page, styles and modules. No worker, account, server or network. */
async function talks(t, rows) {
    const page = await browser.newPage({viewport:{width:390, height:844}, isMobile:true, hasTouch:true, deviceScaleFactor:2})
    t.after(() => page.close())
    await page.route("**/*", route => {
        const path = new URL(route.request().url()).pathname.slice(1) || "index.html"
        if (path === "client.mjs") return route.fulfill({contentType:"text/javascript", body:""})
        if (path === "dots.mjs") {
            const drawings = ["mark", "icons"].map(it => readFileSync(join(root, "docs/ideas/third", it + ".js"), "utf8"))
            return route.fulfill({contentType:"text/javascript", body:drawings.join("\n") + "\nexport {ICONS,mark}; export const CELL='', WHO=[], INKS=[]"})
        }
        const file = [join(web, path), join(root, "assets", path), join(root, "assets/fonts", path),
            ...["own", "carbon"].map(kit => join(root, "window/icons", kit, path.split("/").pop()))].find(existsSync)
        return file ? route.fulfill({path:file}) : route.abort()
    })
    await page.goto("http://localhost/")
    await page.evaluate(async rows => {
        const {talk} = await import("./talk.mjs"), by = id => document.getElementById(id)
        by("pair").hidden = true
        document.querySelector("main").hidden = by("rows").hidden = false
        by("title").textContent = "Trail signs"
        by("reach").textContent = "Here"
        talk({current:"a", reach:"Here", rows, owner:true}, {}, () => {}, () => {}, true)
        await document.fonts.ready
    }, rows)
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390, "nothing is wider than the phone")
    if (process.env.NOVA_PICTURES) {
        mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
        await page.screenshot({path:join(process.env.NOVA_PICTURES, t.name.replaceAll(" ", "-") + ".png")})
    }
    return page
}

const colour = (page, of) => page.evaluate(of => {
    const probe = document.body.appendChild(document.createElement("i"))
    probe.style.color = "var(--alert)"
    const alert = getComputedStyle(probe).color
    probe.remove()
    return [...document.querySelectorAll(of)].filter(it => it.textContent).map(it => [it.textContent, getComputedStyle(it).color === alert])
}, of)

test("what failed is red", async t => {
    const page = await talks(t, [
        {id:"1", line:"Ran the tests, searched and 4 more steps", result:"exit 2", wrong:true, folds:true, open:false},
        {id:"2", line:"Built it", result:"2 passed", wrong:false, folds:true, open:false},
        {id:"3", line:"Ran the tests", sign:"cross", result:"2 failed", wrong:true, open:false},
        {id:"4", now:[{says:"Building it", wrong:"exit 1"}, {says:"Searching the project", wrong:""}]}
    ])
    assert.deepEqual(await colour(page, "#history .came"), [["exit 2", true], ["2 passed", false], ["2 failed", true], ["exit 1", true]])
})

test("an opened change shows its lines", async t => {
    const out = "@@ -1,3 +1,3 @@\n total(items) {\n-    return sum\n+    return cents / 100\n }"
    const page = await talks(t, [
        {id:"1", line:"src/total.ts", lines:[1, 1], open:true, changed:true, bare:false, out, more:true, inside:1},
        {id:"2", line:"src/sign.png", lines:[0, 0], open:false, changed:true, bare:true, inside:1}
    ])
    const says = await page.evaluate(() => ["pre .added", "pre .less", "small"].map(it => document.querySelector("#history " + it).textContent.trim()))
    assert.deepEqual(says, ["+    return cents / 100", "-    return sum", "The rest is on your computer"])
    assert.deepEqual(await page.evaluate(() => [...document.querySelectorAll("#history .step>button")].map(it => it.disabled)), [false, true])
})

test("a long thought is read to its end", async t => {
    const whole = "The price is worked out in two places, so the two can differ. ".repeat(60) + "That is all."
    const page = await talks(t, [{id:"1", line:whole.slice(0, 300), open:true, whole, inside:1}])
    const it = await page.evaluate(() => {
        const thought = document.querySelector(".thought")
        return {says:thought.textContent, cut:[thought.scrollHeight - thought.clientHeight, thought.scrollWidth - thought.clientWidth]}
    })
    assert.deepEqual(it, {says:whole, cut:[0, 0]})
})

test("a step that is opened says that its words come, and keeps the height that they need", async t => {
    const all = n => Array.from({length:n}, (_, i) => "line " + i).join("\n")
    const heights = []
    for (const [n, changed] of [[6, false], [60, false], [6, true]]) for (const comes of [n - 1, undefined]) {
        const row = {id:"1", verb:"Ran", thing:"the tests", line:changed ? "src/total.ts" : undefined, lines:changed ? [1, 1] : undefined,
            open:true, changed, comes, kept:n === 60, out:comes ? "line " + (n - 1) : all(n)}
        const page = await talks(t, [row, {id:"2", line:"Built it", open:false}])
        const [height, says] = await page.evaluate(() => {
            const out = document.querySelector("#history pre.out")
            return [out.offsetHeight, out.textContent]
        })
        assert.equal(says.includes(n === 60 ? "The rest is on your computer" : "The rest is on its way"), !!comes)
        assert.ok(says.includes("line " + (n - 1)), "what is here already stands there")
        heights.push(height)
    }
    assert.deepEqual([heights[0], heights[2], heights[4]], [heights[1], heights[3], heights[5]])
})
