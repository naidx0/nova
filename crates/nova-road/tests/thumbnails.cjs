// Like tools/two_phone.cjs, with Playwright's headless Chromium. Only the worker's files are made up.
const {test, before, after} = require("node:test")
const assert = require("node:assert/strict")
const {existsSync, mkdirSync, readFileSync} = require("node:fs")
const {join, resolve} = require("node:path")
const {chromium} = require("playwright")

const root = resolve(__dirname, "../../.."), web = join(__dirname, "../web")
let browser
before(async () => { browser = await chromium.launch() })
after(async () => browser?.close())

async function phone(t) {
    const page = await browser.newPage({viewport:{width:390, height:844}, isMobile:true, hasTouch:true})
    t.after(() => page.close())
    // No worker, accounts, server or network. Use the phone's own markup, styles, icons and modules.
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
    await page.evaluate(async () => {
        const {loader, talk, came} = await import("./talk.mjs")
        const by = id => document.getElementById(id)
        by("pair").hidden = true
        document.querySelector("main").hidden = by("rows").hidden = false
        by("rows").append(by("writer"))
        by("title").textContent = "Trail signs"
        by("reach").textContent = "Here"
        await document.fonts.ready
        window.requests = []
        loader(batch => requests.push(batch))
        let prior
        window.show = async (current, count, reach = "Here") => {
            const files = Array.isArray(count) ? count : Array.from({length:count}, (_, i) => "Trail " + (i + 1) + ".svg")
            const rows = []
            for (let i = 0; i < files.length; i += 2) {
                rows.push({id:String(i), made:files.slice(i, i + 2).map(file => ({file, name:file}))})
            }
            talk({current, reach, rows, owner:true}, {}, null, null, current !== prior)
            prior = current
            // Wait for all observers in this delivery, even when no request should come.
            await new Promise(resolve => {
                const ready = new IntersectionObserver(() => { ready.disconnect(); setTimeout(resolve) })
                ready.observe(by("history"))
            })
        }
        window.tiles = () => [...document.querySelectorAll(".made .one i")]
        window.hear = (batch, give = () => ({})) => came(batch.files.map(([row, file], i) => ({thread:batch.thread, row, file, ...give(i)})))
        window.sign = i => ({drawing:'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60"><circle cx="' + (32 + 7 * i) +
            '" cy="18" r="9" fill="#f3ce8b"/><path d="M0 60L42 16L65 43L84 26L120 60" fill="#7ca797"/></svg>'})
    })
    return page
}

test("ten visible files finish without another redraw or moving the rows", async t => {
    const page = await phone(t)
    const drained = await page.evaluate(async () => {
        await show("a", 10)
        const before = tiles().map(tile => tile.getBoundingClientRect().toJSON())
        await hear(requests[0], sign)
        if (requests[1]) await hear(requests[1], sign)
        const after = tiles().map(tile => tile.getBoundingClientRect().toJSON())
        return [requests.map(it => it.files.length), tiles().filter(it => it.querySelector("img")).length,
            JSON.stringify(before) === JSON.stringify(after)]
    })
    if (process.env.NOVA_PICTURES) {
        mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
        await page.screenshot({path:join(process.env.NOVA_PICTURES, "trail.png")})
    }
    assert.deepEqual(drained, [[8, 2], 10, true])
})

test("the normal redraw before each reply also drains the queue, even for missing files", async t => {
    const page = await phone(t)
    const result = await page.evaluate(async () => {
        await show("a", 10)
        for (let i = 0; i < requests.length && i < 10; i++) {
            await show("a", 10)
            await hear(requests[i], n => n % 2 ? {picture:"AAAA"} : {})
        }
        await show("b", 0)
        await show("a", 10)
        return [requests.flatMap(it => it.files).length, tiles().filter(it => it.querySelector("img")).length]
    })
    assert.deepEqual(result, [10, 0])
})

test("redraws do not pile up requests and a partial answer frees one place", async t => {
    const page = await phone(t)
    const sizes = await page.evaluate(async () => {
        await show("a", 10)
        await show("a", 10)
        const before = requests.map(it => it.files.length)
        await hear({thread:"a", files:requests[0].files.slice(0, 1)})
        return [before, requests.map(it => it.files.length)]
    })
    assert.deepEqual(sizes, [[8], [8, 1]])
})

test("a dropped request is made again after changing talks, never for the other talk", async t => {
    const page = await phone(t)
    assert.deepEqual(await page.evaluate(async () => {
        await show("a", 2)
        await show("b", 1)
        await hear({thread:"a", files:requests[0].files.slice(0, 1)}, sign)
        const other = tiles().some(it => it.querySelector("img"))
        await show("a", 2)
        return [other, requests.map(it => [it.thread, it.files.length])]
    }), [false, [["a", 2], ["b", 1], ["a", 2]]])
})

test("reconnecting retries a lost request even when the row stayed on screen", async t => {
    const page = await phone(t)
    assert.deepEqual(await page.evaluate(async () => {
        await show("a", 2)
        await show("a", 2, "Away")
        const away = requests.length
        await show("a", 2)
        return [away, requests.length]
    }), [1, 2])
})

test("each copy gets an image, and a cached URL still decodes after coming back", async t => {
    const page = await phone(t)
    assert.deepEqual(await page.evaluate(async () => {
        const files = ["Map.svg", "Map.svg"]
        await show("a", files)
        await hear(requests[0], sign)
        const first = tiles()[0].querySelector("img")
        await show("b", 0)
        await show("a", files)
        const images = tiles().map(it => it.querySelector("img"))
        const again = new Image()
        again.src = images[1]?.src
        return [requests.map(it => it.files.length), images.filter(Boolean).length, images[0] !== first,
            await again.decode().then(() => true, () => false)]
    }), [[1], 2, true, true])
})

test("offscreen files wait, old URLs expire and a recently used one stays", async t => {
    const page = await phone(t)
    const result = await page.evaluate(async () => {
        await show("long", 100)
        const far = requests.some(it => it.files.some(([row]) => row === "0"))
        requests.length = 0
        const live = new Set()
        const create = URL.createObjectURL, revoke = URL.revokeObjectURL
        URL.createObjectURL = blob => { const url = create(blob); live.add(url); return url }
        URL.revokeObjectURL = url => { live.delete(url); revoke(url) }
        for (let i = 0; i < 8; i++) {
            await show(String(i), 8)
            await hear(requests.at(-1), sign)
            if (i === 0) window.start = tiles().map(it => it.querySelector("img").src)
            if (i === 6) await show("0", 2)
        }
        return [far, live.size, start.map(url => live.has(url))]
    })
    assert.deepEqual(result, [false, 60, [true, true, false, false, false, false, true, true]])
})

test("returning during decode keeps the rest of the old batch out of the new talk", async t => {
    const page = await phone(t)
    const result = await page.evaluate(async () => {
        const files = ["Map.png", "Trail.html"]
        await show("a", files)
        const picture = document.createElement("canvas").toDataURL().split(",")[1]
        const decode = HTMLImageElement.prototype.decode
        let release
        HTMLImageElement.prototype.decode = () => new Promise(resolve => { release = resolve })
        const old = hear(requests[0], i => i ? {page:"Old"} : {picture})
        HTMLImageElement.prototype.decode = decode
        await show("b", 0)
        await show("a", files)
        release()
        await old
        const early = tiles().some(tile => tile.querySelector("img, iframe"))
        await hear(requests.at(-1), i => i ? {page:"<p>New</p><script>bad()</script>"} : {picture})
        return [early, requests.map(it => it.files.length)]
    })
    await page.waitForFunction(() => document.querySelector(".made iframe")?.contentDocument?.body?.textContent, null, {timeout:3000})
    const seen = await page.evaluate(async () => {
        const frame = document.querySelector(".made iframe")
        await document.querySelector(".made img").decode()
        return [frame.contentDocument.body.textContent, frame.sandbox.contains("allow-scripts")]
    })
    assert.deepEqual([result, seen], [[false, [2, 2]], ["New", false]])
})
