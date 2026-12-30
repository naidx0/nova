// Like thumbnails.cjs, with Playwright's headless Chromium. Only the worker's files are made up.
const {test, before, after} = require("node:test")
const assert = require("node:assert/strict")
const {existsSync, readFileSync} = require("node:fs")
const {join, resolve} = require("node:path")
const {chromium} = require("playwright")

const root = resolve(__dirname, "../../.."), web = join(__dirname, "../web")
let browser
before(async () => { browser = await chromium.launch() })
after(async () => browser?.close())

test("after a tap on a model all rows stay under the finger", async t => {
    const page = await browser.newPage({viewport:{width:390, height:844}, isMobile:true, hasTouch:true})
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
    // A short list stands on the lower edge, a long one fills the screen and is rolled.
    for (const many of [3, 40]) {
        const [was, is, words] = await page.evaluate(async many => {
            const {models} = await import("./draw.mjs")
            await document.fonts.ready
            const names = Array.from({length:many}, (_, n) => "Birch " + n)
            const show = (on, for_new) => {
                const rows = [{head:"Claude Code"}, ...names.map((name, n) => ({n, name, title:name, on:n === on}))]
                models({current:"a", asksWho:true, choosing:{rows, efforts:["Low", "High"], effort:1, for_new}}, () => true)
                document.getAnimations().forEach(it => it.finish())
                return [...document.querySelectorAll("#sheet .choice")].map(it => it.getBoundingClientRect().top)
            }
            return [show(0, null), show(1, "Use for new chats on this phone"), document.getElementById("sheet").textContent]
        }, many)
        assert.equal(was.length, many)
        assert.deepEqual(is, was)
        assert.match(words, /Use for new chats on this phone/)
    }
})
