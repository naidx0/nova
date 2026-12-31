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
async function talks(t, rows, more = {}) {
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
    await page.evaluate(async ([rows, more]) => {
        const {talk} = await import("./talk.mjs"), by = id => document.getElementById(id)
        by("pair").hidden = true
        document.querySelector("main").hidden = by("rows").hidden = false
        by("title").textContent = "Trail signs"
        by("reach").textContent = "Here"
        talk({current:"a", reach:"Here", rows, owner:true, ...more}, {}, () => {}, () => {}, true)
        await document.fonts.ready
    }, [rows, more])
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 390, "nothing is wider than the phone")
    await shot(page, t.name.replaceAll(" ", "-"))
    return page
}

async function shot(page, name) {
    if (!process.env.NOVA_PICTURES) return
    mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
    await page.screenshot({path:join(process.env.NOVA_PICTURES, name + ".png")})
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

test("the page of a helper says under its name how it ran each time, and nothing of it is cut", async t => {
    const how = [["Claude Code, Opus 5.6, High", "DESKTOP, Windows", "Folder shop", "Asks before commands", "Account Work", "Began 9:14"],
        ["Claude Code, Sonnet 5.6", "MacBook Pro of the workshop, macOS", "Its own copy, branch naid/opening-hours", "Only reads", "Began 9:40", "Ended 9:52"]]
    const page = await talks(t, [{id:"1", from:"Trail signs", text:"Read the hours."}], {how})
    const lines = page.locator("#how p")
    assert.deepEqual(await lines.evaluateAll(all => all.map(it => [...it.children].map(it => it.textContent))), how)
    assert.equal(await lines.evaluateAll(all => all.flatMap(it => [...it.children]).filter(it => it.scrollWidth > it.clientWidth).length), 0)
    assert.ok(await page.locator("#how").evaluate(it => it.scrollTop === 0 && it.scrollHeight <= it.clientHeight), "two runs are there whole")
    const [head, own, talk] = await page.evaluate(() => ["header", "#how", "#history"].map(it => document.querySelector(it).getBoundingClientRect().toJSON()))
    assert.ok(own.top >= head.bottom - 1 && talk.top >= own.bottom - 1, JSON.stringify([head, own, talk]))
    await shot(page, "how-it-ran")
})

test("each who helps says where it ran, or one line says it for all", async t => {
    const one = (name, ran) => ({thread:name, name, who:[0, "#888"], role:"", state:"fresh", says:"Done", since:0, took:"2 min", next:[], ran})
    const view = all => ({says:"2 done", done:true, all, ran:all[0].ran ? null : "All on DESKTOP"})
    for (const [all, says] of [[[one("Till", "Follows DESKTOP"), one("Prices", "Cloud")], ["Follows DESKTOP", "Cloud"]], [[one("Till"), one("Prices")], ["All on DESKTOP"]]]) {
        const page = await talks(t, [{id:"1", by:"you", text:"Look."}], {helping:view(all)})
        await page.locator("#helping button").click()
        assert.deepEqual(await page.locator("#sheet .ran").allTextContents(), says)
        await shot(page, "ran-" + says.length)
    }
})

/** An answer with its sources as `talk.rs` writes it, and the line under it. */
const cites = (n, at = 0) => `<a class="cites" data-at="${at}" aria-label="Source ${n}, Page ${n}, site${n}.example" href="https://site${n}.example/">${n}</a>`
const words = with_them => [`<p>It leaves every 20 minutes from the old pier${with_them ? cites(1) : ""}, and on Sundays the last one goes at eight${with_them ? cites(1) + cites(6, 1) : ""}. A night boat is planned${with_them ? '<span class="cites" data-at="0" role="note" aria-label="Source 9, Not read by Nova">9</span>' : ""}.</p>`]
const sources = open => [
    {id:"1", html:words(true), sources:open},
    {id:"2", pages:"3 pages, 2 disagree", open, ...open ? {all:[
        {name:"The ferry to the island", site:"harbour.example", url:"https://harbour.example/ferry", against:"Disagrees, 14 May 2026"},
        {name:"What it costs", site:"town.example", url:"https://town.example/prices", against:"Disagrees, 2 September 2026"},
        {name:"A name that is far too long for the line of a phone and goes on and on", site:"boats.example", url:"https://boats.example/sunday"}
    ], rest:"2 could not be read", not:["town.example/old/ferry: Not there", "club.example/ferry: Needs a sign-in"]} : {}}
]
const numbers = page => page.evaluate(() => [...document.querySelectorAll(".cites")].filter(it => getComputedStyle(it).opacity === "1").map(it => it.textContent))
const high = page => page.evaluate(() => document.querySelector(".answer").getBoundingClientRect().height)

test("an answer shows no number until one taps on what it says", async t => {
    const page = await talks(t, sources(false)), bare = await talks(t, [{id:"1", html:words(false)}])
    assert.deepEqual(await numbers(page), [])
    assert.equal(await high(page), await high(bare), "as high as without a source")
    const tap = async words => {
        const [x, y] = await page.evaluate(words => {
            const walk = document.createTreeWalker(document.querySelector(".answer"), NodeFilter.SHOW_TEXT)
            while (walk.nextNode()) {
                const from = walk.currentNode.data.indexOf(words), range = document.createRange()
                if (from < 0) continue
                range.setStart(walk.currentNode, from)
                range.setEnd(walk.currentNode, from + 3)
                const it = range.getBoundingClientRect()
                return [it.x + 3, it.y + it.height / 2]
            }
        }, words)
        await page.touchscreen.tap(x, y)
        await page.waitForTimeout(300)
    }
    await tap("on Sundays")
    assert.deepEqual(await numbers(page), ["1", "6"])
    const at = await page.evaluate(() => [...document.querySelectorAll(".shows")].map(it => it.getBoundingClientRect()).map(it => [it.left, it.right]))
    assert.ok(at[1][0] >= at[0][1] - 1, "beside each other")
    await tap("A night")
    assert.deepEqual(await numbers(page), ["9"])
    assert.equal(await high(page), await high(bare), "nothing moves")
    await tap("A night")
    assert.deepEqual(await numbers(page), [], "and once more puts it away")
    const [line] = await page.evaluate(() => [...document.querySelectorAll(".reads")].map(it => it.textContent))
    assert.equal(line, "3 pages, 2 disagree")
})

test("one tap shows which pages were read", async t => {
    const page = await talks(t, sources(true))
    assert.deepEqual(await numbers(page), ["1", "1", "6", "9"])
    const all = await page.evaluate(() => [...document.querySelectorAll(".reads a")].map(it => [it.href, it.getBoundingClientRect().height]))
    assert.deepEqual(all.map(it => it[0]), ["https://harbour.example/ferry", "https://town.example/prices", "https://boats.example/sunday"])
    assert.ok(all.every(it => it[1] >= 40 && it[1] <= 60), "a line each that a finger finds: " + JSON.stringify(all))
    assert.equal(await page.evaluate(() => document.querySelector(".reads details").open), false)
    await page.tap(".reads summary")
    assert.equal(await page.evaluate(() => document.querySelector(".reads details").innerText), "2 could not be read\ntown.example/old/ferry: Not there\nclub.example/ferry: Needs a sign-in")
})
