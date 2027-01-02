// Like models.cjs, with Playwright's headless Chromium. Only the worker's files are made up.
const {test, before, after} = require("node:test")
const assert = require("node:assert/strict")
const {existsSync, readFileSync} = require("node:fs")
const {join, resolve} = require("node:path")
const {chromium} = require("playwright")

const root = resolve(__dirname, "../../.."), web = join(__dirname, "../web"), pictures = process.env.NOVA_PICTURES
let browser
before(async () => { browser = await chromium.launch() })
after(async () => browser?.close())

async function opens(t, width) {
    const page = await browser.newPage({viewport:{width, height:844}, isMobile:true, hasTouch:true, deviceScaleFactor:2})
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
    await page.evaluate(async () => {
        const {question, aside} = await import("./talk.mjs")
        await document.fonts.ready
        window.said = []
        document.querySelectorAll("body > [hidden]").forEach(it => it.hidden = false)
        // As `talk` does it in the tray: the first one that was not put aside, or one line for all of them.
        window.shows = rows => {
            const ask = rows.find(it => !it.aside), press = (...it) => said.push(it)
            document.body.replaceChildren(Object.assign(document.createElement("div"), {id:"tray"}))
            tray.append(ask ? question(ask, rows, press) : aside(rows, press))
        }
    })
    return page
}

const row = (ask, more) => ({ask, text:"Which pages should be in it?", choices:["Prices", "Opening hours", "Contact"], notes:["", "", ""], why:"", many:false, aside:false, ticks:[], ...more})

test("a question is put aside with one tap, with all that is ticked, and a tap on its line brings it back", async t => {
    for (const width of [390, 320]) {
        const page = await opens(t, width)
        await page.evaluate(rows => shows(rows), [row("a", {many:true, ticks:[0]}), row("b", {text:"By when?"})])
        const button = await page.getByRole("button", {name:"Minimize"}).boundingBox()
        assert.ok(button.width >= 44 && button.height >= 44 && button.x + button.width <= width, JSON.stringify(button))
        await page.getByText("Contact").tap()
        if (pictures) await page.screenshot({path:join(pictures, `phone-question-${width}.png`)})
        await page.getByRole("button", {name:"Minimize"}).tap()
        assert.deepEqual(await page.evaluate(() => said), [["aside", {asks:["a", "b"], aside:true, ticks:[0, 2]}]])
        // Its desk says so, and then it is one line for both.
        await page.evaluate(rows => { said.length = 0; shows(rows) }, [row("a", {many:true, aside:true, ticks:[0, 2]}), row("b", {aside:true})])
        const line = page.locator("#tray button")
        assert.equal(await line.count(), 1)
        assert.equal((await line.innerText()).trim(), "2 questions")
        assert.ok((await line.boundingBox()).height >= 44)
        if (pictures) await page.screenshot({path:join(pictures, `phone-aside-${width}.png`)})
        await line.tap()
        assert.deepEqual(await page.evaluate(() => said), [["aside", {asks:["a", "b"], aside:false}]])
        // One alone is named, with how far one got.
        await page.evaluate(rows => shows(rows), [row("a", {many:true, aside:true, ticks:[0, 2]})])
        assert.match(await line.innerText(), /^Which pages should be in it\?\s*2 picked$/)
        // One that came later was seen by nobody, and shows itself.
        await page.evaluate(rows => shows(rows), [row("a", {aside:true}), row("b", {text:"By when?"})])
        assert.match(await page.locator("#tray h3").innerText(), /By when\?\s*1 more/)
        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false, "nothing is wider than the phone")
    }
})
