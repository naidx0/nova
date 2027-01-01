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

test("what went into the work is whole and what waits is pale", async t => {
    const mine = (id, text, note, waits) => ({id, by:"you", text, note, waits, again:false, back:true, backs:"Take back", now:waits, files:[]})
    const page = await talks(t, [
        {id:"1-0", by:"you", text:"Put the prices into the page.", files:[]},
        {id:"2-0", by:"", text:"I am at the first of them."},
        mine("3-0", "Use the till of the shop", "Sent", false),
        mine("4-0", "Then write the letter to the oven maker", "Queued", true)
    ])
    const looks = await page.evaluate(() => [...document.querySelectorAll("#history .you")].map(it => {
        const {backgroundColor, outlineStyle} = getComputedStyle(it)
        return [backgroundColor, outlineStyle]
    }))
    assert.deepEqual(looks[1], looks[0], "as any other")
    assert.equal(looks[2][1], "dotted")
    assert.notEqual(looks[2][0], looks[0][0])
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

/** An answer that was looked up, as `talk.rs` writes it, with the small numbers that its agent wrote, and the line under it. */
const looked_up = open => [
    {id:"1", html:['<p>It leaves every 20 minutes from the old pier <a class="cites" href="https://harbour.example/ferry">1</a><a class="cites" href="https://town.example/prices">[2]</a>, and on Sundays the last one goes at eight.</p>']},
    {id:"2", pages:"3 pages", open, ...open ? {all:[
        {name:"The ferry to the island", site:"harbour.example", url:"https://harbour.example/ferry"},
        {name:"town.example/prices", site:null, url:"https://town.example/prices"},
        {name:"A name that is far too long for the line of a phone and goes on and on", site:"boats.example", url:"https://boats.example/sunday"}
    ], rest:"2 could not be read", not:["town.example/old/ferry: Not there", "club.example/ferry: Needs a sign-in"]} : {}}
]
const texts = (page, of) => page.evaluate(of => [...document.querySelectorAll(of)].map(it => it.textContent), of)

test("an answer from the web says how many pages it comes from", async t => {
    const page = await talks(t, looked_up(false))
    assert.deepEqual(await texts(page, ".reads"), ["3 pages"])
    assert.equal(await page.evaluate(() => document.querySelector(".reads button").ariaExpanded), "false")
    const [small, line, raised] = await page.evaluate(() => {
        const [one, p] = [".cites", ".answer p"].map(it => document.querySelector(it)), at = document.createRange()
        at.selectNode(p.firstChild)
        const [words, number] = [at.getClientRects()[0], one.getClientRects()[0]]
        return [parseFloat(getComputedStyle(one).fontSize) < parseFloat(getComputedStyle(p).fontSize), parseFloat(getComputedStyle(p).lineHeight), number.bottom < words.bottom - 3]
    })
    assert.ok(small && raised, "the number is small and stands higher")
    assert.equal(await page.evaluate(() => document.querySelector(".answer p").getBoundingClientRect().height) % line, 0, "and its line is as high as any other")
})

test("one tap shows which pages an answer comes from", async t => {
    const page = await talks(t, looked_up(true))
    const all = await page.evaluate(() => [...document.querySelectorAll(".reads a")].map(it => [it.href, it.rel, it.getBoundingClientRect().height]))
    assert.deepEqual(all.map(it => it[0]), ["https://harbour.example/ferry", "https://town.example/prices", "https://boats.example/sunday"])
    assert.ok(all.every(it => it[1] === "noreferrer" && it[2] >= 40 && it[2] <= 60), "a line each that a finger finds: " + JSON.stringify(all))
    assert.deepEqual(await texts(page, ".reads a small"), ["harbour.example", "boats.example"], "an address says its site by itself")
    assert.equal(await page.evaluate(() => document.querySelector(".reads details").open), false)
    await page.tap(".reads summary")
    assert.equal(await page.evaluate(() => document.querySelector(".reads details").innerText), "2 could not be read\ntown.example/old/ferry: Not there\nclub.example/ferry: Needs a sign-in")
})

test("a message that waits for its plan has the still sign of a limit and no clock", async t => {
    const until = "Plan opens at 14:29", page = await talks(t, [{id:"1", by:"you", text:"Look."}], {running:true, now:[Date.now() - 65_000, until, "limit"]})
    const at = () => page.evaluate(() => [document.querySelector("#now").textContent,
        ...[".pause", "canvas", "time"].map(it => document.querySelectorAll("#now > :not([inert]) " + it).length)])
    assert.deepEqual(await at(), [until, 1, 0, 0])
    // Once its plan is open it works, in the same line.
    await page.evaluate(async () => {
        const {talk} = await import("./talk.mjs")
        talk({current:"a", reach:"Here", rows:[], owner:true, running:true, now:[Date.now() - 65_000, "Thinking", "think"]}, {}, () => {}, () => {}, false)
    })
    assert.deepEqual((await at()).slice(1), [0, 1, 1])
})

test("in the Inbox one that waits for its plan says until when, and can be stopped", async t => {
    const page = await talks(t, [])
    const row = {thread:"a", name:"Trail signs", does:"Waits for the limit of its plan", state:"limit", stands:"Until 14:29", since:null, deep:0}
    await page.evaluate(async row => {
        const {inbox} = await import("./inbox.mjs")
        document.getElementById("talk")?.setAttribute("hidden", "")
        document.getElementById("control").hidden = false
        inbox({reach:"Here", inbox:{count:[0, 0, 0, 0], rows:[], through:[], works:[row], learned:[], done:[]}}, () => {}, () => {})
        // What came this moment takes no press.
        await new Promise(then => setTimeout(then, 400))
        document.querySelectorAll("#counts button")[1].click()
    }, row)
    const cards = page.locator("#cards > :not([inert])")
    await shot(page, "in-progress-at-its-limit")
    assert.deepEqual([await cards.locator(".entry .pause").count(), await cards.locator("canvas").count(), await cards.locator("time").count()], [1, 0, 0])
    assert.match(await page.locator("#cards").textContent(), /Until 14:29/)
    assert.equal(await cards.getByRole("button", {name:"Stop"}).count(), 1)
    assert.equal(await page.locator("#cards > p.quiet").count(), 0, "it does not say that nobody is there")
})

/** "Who presses a line keeps that line under the pointer. What it opens comes below it, however high it is", and the phone the same (130, #743). */
test("a line that is pressed stays under the finger", async t => {
    const said = n => ({id:"s" + n, text:"Part " + n + " of it is right, and there is more to say about it than fits on one line of a phone.", md:true, live:false})
    const line = open => ({id:"line", fold:"Ran 12 commands, read 4 files", result:"1 min 30 s", wrong:false, open})
    const inside = Array.from({length:12}, (_, n) => ({id:"i" + n, line:"Ran part " + n, sign:"check", result:"passed", wrong:false, open:false, inside:1}))
    const before = Array.from({length:20}, (_, n) => said(n)), after = [said(20), said(21), said(22)]
    const page = await talks(t, [...before, line(false), ...after])
    const top = () => page.evaluate(() => document.querySelector(".worked").getBoundingClientRect().top)
    const was = await top()
    await page.locator(".worked").tap()
    await page.evaluate(async rows => {
        const {talk} = await import("./talk.mjs")
        talk({current:"a", reach:"Here", rows, owner:true}, {}, () => {}, () => {}, false)
    }, [...before, line(true), ...inside, ...after])
    const now = await top(), under = 844 - was
    assert.ok(under > 200, "what it opens has room: " + under)
    assert.ok(Math.abs(now - was) <= 1, `the line went from ${was} to ${now}`)
})

const part = n => ({id:"s" + n, text:"Part " + n + " of it is right, and there is more to say about it than fits on one line of a phone.", md:true, live:false})
const parts = (from, to) => Array.from({length:to - from}, (_, n) => part(from + n))
const folded = (open, steps = 12) => [{id:"line", fold:"Ran 12 commands, read 4 files", result:"1 min 30 s", wrong:false, open},
    ...open ? Array.from({length:steps}, (_, n) => ({id:"i" + n, line:"Ran part " + n, sign:"check", result:"passed", wrong:false, open:false, inside:1})) : []]
/** What the worker sends next for the same talk. */
const comes = (page, rows) => page.evaluate(async rows => {
    const {talk} = await import("./talk.mjs")
    talk({current:"a", reach:"Here", rows, owner:true}, {}, () => {}, () => {}, false)
}, rows)
const at = (page, of = ".worked") => page.evaluate(of => document.querySelector(of).getBoundingClientRect().top, of)
const from_end = page => page.evaluate(() => {
    const it = document.getElementById("history")
    return it.scrollHeight - it.clientHeight - it.scrollTop
})

test("words that come before and after what a press opens move nothing", async t => {
    const page = await talks(t, [...parts(0, 20), ...folded(false), ...parts(20, 23)]), was = await at(page)
    await page.locator(".worked").tap()
    for (const [n, rows] of [
        [...parts(0, 20), ...folded(false), ...parts(20, 26)],
        [...parts(0, 20), ...folded(true), ...parts(20, 26)],
        [...parts(0, 20), ...folded(true), ...parts(20, 30)],
        [...parts(0, 16), ...folded(true), ...parts(20, 30)]
    ].entries()) {
        await comes(page, rows)
        await page.waitForTimeout(300)
        assert.ok(Math.abs(await at(page) - was) <= 1, `view ${n}: the line went from ${was} to ${await at(page)}`)
    }
})

test("who shuts the line again is at the end as before, and goes on with the words", async t => {
    const page = await talks(t, [...parts(0, 20), ...folded(false), ...parts(20, 23)]), was = await at(page)
    for (const open of [true, false]) {
        await page.locator(".worked").tap()
        await comes(page, [...parts(0, 20), ...folded(open), ...parts(20, 23)])
        await page.waitForTimeout(300)
        assert.ok(Math.abs(await at(page) - was) <= 1, `open ${open}: the line went from ${was} to ${await at(page)}`)
    }
    await comes(page, [...parts(0, 20), ...folded(false), ...parts(20, 26)])
    assert.ok(await from_end(page) <= 1)
})

test("who sits at the end and pressed nothing goes on with the words", async t => {
    const page = await talks(t, [...parts(0, 20), ...folded(false), ...parts(20, 23)])
    await comes(page, [...parts(0, 20), ...folded(false), ...parts(20, 26)])
    assert.ok(await from_end(page) <= 1)
    // What opens a sheet, or nothing at all, holds no place.
    await page.locator("article").last().tap()
    await comes(page, [...parts(0, 20), ...folded(false), ...parts(20, 29)])
    assert.ok(await from_end(page) <= 1)
})

test("a sent message lets go of the line that was pressed", async t => {
    const page = await talks(t, [...parts(0, 20), ...folded(false), ...parts(20, 23)])
    await page.locator(".worked").tap()
    await comes(page, [...parts(0, 20), ...folded(true), ...parts(20, 23)])
    assert.ok(await from_end(page) > 48)
    await page.evaluate(async () => (await import("./talk.mjs")).sends())
    await comes(page, [...parts(0, 20), ...folded(true), ...parts(20, 23), {id:"mine", by:"you", text:"And the prices?"}])
    assert.ok(await from_end(page) <= 1)
})

test("a long message of mine that is shown whole stays under the finger", async t => {
    const long = {id:"long", by:"you", text:"The price is worked out in two places. ".repeat(40)}
    const page = await talks(t, [...parts(0, 20), long, part(20)]), was = await at(page, ".said.you")
    await page.locator(".said.you .more").tap()
    await comes(page, [...parts(0, 20), long, ...parts(20, 22)])
    assert.ok(Math.abs(await at(page, ".said.you") - was) <= 1, `it went from ${was} to ${await at(page, ".said.you")}`)
})

test("who shuts what could not be read goes on with the words", async t => {
    const all = [...parts(0, 20), ...looked_up(true)], page = await talks(t, all)
    for (const open of [true, false]) {
        await page.locator(".reads summary").tap()
        assert.equal(await page.evaluate(() => document.querySelector(".reads details").open), open)
    }
    await comes(page, all)
    await comes(page, [...all, ...parts(20, 26)])
    assert.ok(await from_end(page) <= 1)
})
