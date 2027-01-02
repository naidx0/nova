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
            return route.fulfill({contentType:"text/javascript", body:drawings.join("\n") + "\nexport {ICONS,mark}; export const MAKERS={'':''}"})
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

/** One turn with these things, as the engine says them. */
const turn = (page, made, more = {}) => page.evaluate(async ([made, more]) => {
    const {talk} = await import("./talk.mjs")
    window.pressed = []
    const rows = [{id:"w-1", by:"agent", html:["<p>The shop is ready.</p>"], ...more.words}, ...made.length ? [{id:"m-1", made}] : []]
    talk({current:"t", reach:"Here", rows, owner:more.owner ?? true}, {}, (...it) => { pressed.push(it); return true }, null, true)
    await new Promise(resolve => setTimeout(resolve, 60))
}, [made, more])
const shop = {name:"shop.html", kind:"Page", file:"/shop/shop.html", main:true}
const others = ["notes.md", "prices.csv", "old.png"].map(name => ({name, kind:"File", file:"/shop/" + name}))
const result = page => page.evaluate(() => {
    const card = document.querySelector(".result"), tile = card?.querySelector("i.look"), at = it => it && (({x, y, width, height}) => [x, y, width, height].map(Math.round))(it.getBoundingClientRect())
    return {many:document.querySelectorAll(".result").length, says:card?.innerText.split("\n").filter(Boolean), card:at(card), tile:at(tile),
        seen:!!tile?.querySelector("img,iframe"), rows:document.querySelectorAll(".made .one, .made .old").length, more:document.querySelector(".made .more")?.textContent ?? null}
})

test("the result of a turn is one card as wide as the words, and its place is there before its picture", async t => {
    const page = await phone(t)
    await turn(page, [shop, ...others])
    const before = await result(page), words = await page.evaluate(() => document.querySelector(".answer").getBoundingClientRect().width)
    assert.deepEqual([before.many, before.says, before.rows, before.more], [1, ["shop.html", "Page", "Open"], 0, "3 more"])
    assert.ok(Math.abs(before.card[2] - words) < 2 && before.tile[3] > 140 && before.tile[3] <= 320, JSON.stringify(before))
    assert.equal(before.seen, false)
    await page.evaluate(() => hear(requests[0], () => ({page:"<body style='margin:0;background:#f4e9d8'><h1 style='padding:24px'>Bread and rolls</h1><p style='padding:0 24px'>Fresh at seven, every day.</p></body>"})))
    await page.waitForTimeout(100)
    const after = await result(page)
    assert.deepEqual([after.seen, after.card, after.tile], [true, before.card, before.tile])
    if (process.env.NOVA_PICTURES) await page.screenshot({path:join(process.env.NOVA_PICTURES, "result.png")})
    await page.locator(".result").tap()
    assert.deepEqual(await page.evaluate(() => pressed.map(it => [it[0], it[1].file])), [["look", "/shop/shop.html"]])
})

test("a result without a picture is its line, and who may not open it gets no Open", async t => {
    const page = await phone(t)
    await turn(page, [shop])
    await page.evaluate(() => hear(requests[0]))
    await page.waitForTimeout(50)
    const none = await result(page)
    assert.deepEqual([none.tile ?? null, none.says, none.more], [null, ["shop.html", "Page", "Open"], null])
    await turn(page, [{...shop, name:"plan.pdf", kind:"PDF", file:"/shop/plan.pdf"}])
    assert.equal((await result(page)).tile ?? null, null)
    await turn(page, [shop], {owner:false})
    const guest = await result(page)
    assert.deepEqual([guest.tile ?? null, guest.says], [null, ["shop.html", "Page"]])
})

test("who waits for a yes stands under what Nova says, three of them and then how many more", async t => {
    const page = await phone(t)
    const waits = ["Newsletter", "Opening hours", "Prices", "Old photos"].map((name, i) => ({thread:"s" + i, name, asks:"May I send " + i + "?"}))
    await turn(page, [], {words:{waits}})
    const says = () => page.evaluate(() => [...document.querySelectorAll(".result")].map(it => it.innerText.split("\n").filter(Boolean)))
    assert.deepEqual(await says(), waits.slice(0, 3).map(it => [it.name, it.asks, "Open"]))
    if (process.env.NOVA_PICTURES) await page.screenshot({path:join(process.env.NOVA_PICTURES, "asks.png")})
    await page.locator(".waits-here .more").tap()
    assert.equal((await says()).length, 4)
    await page.locator(".result").nth(1).tap()
    assert.deepEqual(await page.evaluate(() => pressed), [["open", {thread:"s1"}]])
})

/** As the engine makes them out of the words of an agent. */
const shot = (file, says) => `<span class="shot" role="button" aria-label="Open ${says}" data-file="${file}"><i></i><small>${says}</small></span>`
const answers = (page, reach = "Here", changed = true) => page.evaluate(async ([html, reach, changed]) => {
    const {talk} = await import("./talk.mjs")
    window.presses ??= []
    talk({current:"a", reach, which:{nick:"Studio", made:"studio"}, owner:true, rows:[{id:"1", html}]}, {}, (...it) => presses.push(it), null, changed)
    await new Promise(resolve => setTimeout(resolve, 100))
}, [["<p>The till is calmer now.</p>", `<p>The till</p><div class="shots both">${shot("was.png", "Last week")}${shot("is.png", "Now")}</div>`,
    `<div class="shots">${["Night", "Black", "Paper", "Narrow"].map(it => shot(it + ".png", it)).join("")}</div>`], reach, changed])

test("the pictures of an answer come into their places and a press shows one large", async t => {
    const page = await phone(t)
    await answers(page)
    const got = await page.evaluate(async () => {
        const asked = requests.flatMap(it => it.files)
        const draw = (w, h, sky) => {
            const it = Object.assign(document.createElement("canvas"), {width:w, height:h}), on = it.getContext("2d")
            on.fillStyle = sky; on.fillRect(0, 0, w, h)
            on.fillStyle = "#ecbe54"; on.fillRect(w / 8, h / 5, w / 3, h / 8); on.fillRect(w / 8, h / 2, w * .7, h / 4)
            return it.toDataURL("image/png").split(",")[1]
        }
        const {came} = await import("./talk.mjs"), skies = {"was.png":"#54412c", "is.png":"#1f3a4d", "Night.png":"#1b2030"}
        await came(asked.map(([row, file, room]) => ({thread:"a", row, file, room, ...file === "Black.png"
            ? {says:"This image no longer exists"} : {picture:draw(480, 300, skies[file] ?? "#333333")}})))
        const tiles = [...document.querySelectorAll(".shot>i")]
        await Promise.all([...document.querySelectorAll(".shot img")].map(it => it.decode()))
        const [was, is, third] = tiles.map(it => it.getBoundingClientRect())
        document.querySelector(".shot").click()
        const row = document.querySelector(".shots:not(.both)")
        return {asked, seen:tiles.map(it => !!it.querySelector("img")), says:tiles[3].textContent, beside:was.top === is.top && was.width === is.width, whole:Math.round(third.width) === 288,
            swipes:row.scrollWidth > row.clientWidth, page:document.documentElement.scrollWidth <= innerWidth, presses}
    })
    if (process.env.NOVA_PICTURES) {
        mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
        await page.evaluate(() => document.querySelector("dialog[open]")?.close())
        await page.waitForTimeout(600)
        await page.screenshot({path:join(process.env.NOVA_PICTURES, "phone-pictures.png")})
    }
    assert.deepEqual(got.asked.slice(0, 3), [["1", "was.png", [540, 1040]], ["1", "is.png", [540, 1040]], ["1", "Night.png", [1080, 540]]])
    assert.ok(got.asked.length < 6, "those further along the row wait until somebody swipes")
    assert.deepEqual([got.seen.slice(0, 3), got.says], [[true, true, true], "This image no longer exists"])
    assert.ok(got.beside && got.whole && got.swipes && got.page, JSON.stringify(got))
    assert.deepEqual(got.presses[0].slice(0, 2).map(it => it.file ?? it), ["look", "was.png"])
    assert.equal(got.presses[0][1].shot, true, "as a picture of an answer, not as a file to read")
})

test("a picture not seen yet says which computer has it while that is away, and comes when it is back", async t => {
    const page = await phone(t)
    const says = () => page.evaluate(() => [...document.querySelectorAll(".shot>i")].slice(0, 3).map(it => it.textContent))
    await answers(page, "Away")
    assert.deepEqual([await says(), await page.evaluate(() => requests.length)], [Array(3).fill("On Studio, which is offline"), 0])
    if (process.env.NOVA_PICTURES) {
        mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
        await page.screenshot({path:join(process.env.NOVA_PICTURES, "phone-pictures-away.png")})
    }
    await answers(page, "Here", false)
    assert.deepEqual(await says(), ["", "", ""])
    assert.ok(await page.evaluate(() => requests.flatMap(it => it.files).length >= 3), "asked for by itself")
})

test("one that cannot be read says so, and a drawing may begin with an empty line", async t => {
    const page = await phone(t)
    await answers(page)
    const says = await page.evaluate(async () => {
        const {came} = await import("./talk.mjs")
        const given = {"was.png":btoa("GIF89a"), "is.png":btoa('\u00ef\u00bb\u00bf\n <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9" width="9" height="9"><rect width="9" height="9"/></svg>')}
        await came(requests.flatMap(it => it.files).filter(it => given[it[1]]).map(([row, file, room]) => ({thread:"a", row, file, room, picture:given[file]})))
        return [...document.querySelectorAll(".both .shot>i")].map(it => it.querySelector("img") ? "a picture" : it.textContent)
    })
    assert.deepEqual(says, ["Can't show this as an image", "a picture"])
})

test("one that was missing is asked for again when somebody comes back, or the computer does", async t => {
    const page = await phone(t)
    const missing = () => page.evaluate(async () => {
        const {came} = await import("./talk.mjs"), all = requests.splice(0).flatMap(it => it.files)
        await came(all.map(([row, file, room]) => ({thread:"a", row, file, room, says:"This image no longer exists"})))
        return all.length
    })
    await answers(page)
    const first = await missing()
    assert.ok(first >= 3)
    await answers(page, "Here", false)
    assert.equal(await missing(), 0, "not while it stands there")
    await answers(page, "Away", false)
    await answers(page, "Here", false)
    assert.equal(await missing(), first, "the computer is back")
    await page.evaluate(() => show("b", 0))
    await answers(page)
    assert.equal(await missing(), first, "somebody comes back")
})
