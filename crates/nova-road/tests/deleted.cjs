// No server, passkey or connection. Deliver the worker's deltas to the real client in a fresh page.
const {strict:assert} = require("node:assert")
const {existsSync, readFileSync, mkdirSync} = require("node:fs")
const {join, resolve} = require("node:path")
const {test} = require("node:test")
const {chromium} = require("playwright")
const root = resolve(__dirname, "../../..")

test("an edit survives deletion between redraws and the same worker accepts the next send", async t => {
    const browser = await chromium.launch({executablePath:process.env.CHROMIUM})
    t.after(() => browser.close())
    const page = await browser.newPage({viewport:{width:390, height:844}, isMobile:true, hasTouch:true, serviceWorkers:"block"})
    const errors = []
    page.setDefaultTimeout(4000)
    page.on("pageerror", error => errors.push(error.message))
    page.on("console", message => { if (message.type() === "error") console.log(message.text()) })
    await page.route("**/*", route => {
        const path = new URL(route.request().url()).pathname.slice(1) || "index.html"
        const js = body => route.fulfill({contentType:"text/javascript", body})
        if (path === "vault.mjs") return js("export function unlock(){return {}} export function open(){} export function seal(){}")
        if (path === "dots.mjs") {
            const drawings = ["mark","icons"].map(it => readFileSync(join(root, "docs/ideas/third", it + ".js"), "utf8"))
            return js(drawings.join("\n") + "\nexport {ICONS,mark}; export const CELL='', WHO=[], INKS=[]")
        }
        const file = [join(root, "crates/nova-road/web", path), join(root, "assets", path), join(root, "assets/fonts", path),
            ...["own","carbon","material"].map(kit => join(root, "window/icons", kit, path.split("/").pop()))].find(existsSync)
        return file ? route.fulfill({path:file}) : route.abort()
    })
    await page.addInitScript(() => {
        window.Worker = class {
            constructor() { window.phone = this }
            sent = []
            stopped = false
            postMessage(message) { if (message?.serial) this.sent.push(message) }
            terminate() { this.stopped = true }
        }
    })
    await page.goto("http://localhost/")
    await page.fill("#link", "invitation")
    await page.fill("#digits", "123456")
    await page.click("#connect")
    await page.waitForFunction(() => window.phone?.onmessage != null)
    const hear = (ack, view, note) => page.evaluate(data => phone.onmessage({data}), {ack, view, note, awake:0, words:{}})
    const rows = {from:0, gone:0, fresh:[]}
    const two = {id:"two", name:"Harbour"}
    const next = {current:"two", draft:"Another draft", threads:[two]}
    await hear(0, {current:"one", draft:"", rows, computer:"Desk", owner:true, reach:"Here",
        threads:[{id:"one", name:"River"}, two], others:[], settled:[], inbox:{count:[0,0,0,0]}})
    assert.equal(await page.textContent("#title"), "River")
    const sent = () => page.evaluate(() => phone.sent)
    assert.deepEqual(await sent(), [{action:"prints", serial:1, thread:"one", calls:[]}])
    await hear(1, {})
    await page.fill("#draft", "First")
    await page.fill("#draft", "Last line 雨")
    await page.click("#send")
    await hear(1, next)
    const early = [await page.textContent("#title"), await page.inputValue("#draft")]
    await hear(2, {}, "This changed in the meantime. Review it again.")
    assert.equal(await page.evaluate(() => phone.stopped), false)
    assert.deepEqual(early, ["River", "Last line 雨"])
    assert.equal(await page.textContent("#title"), "Harbour")
    assert.equal(await page.inputValue("#draft"), "Another draft")
    assert.deepEqual((await sent()).slice(1), [
        {action:"edit", serial:2, thread:"one", text:"First", was:""},
        {action:"recover", serial:3, thread:"one", text:"Last line 雨"}
    ])
    await page.fill("#draft", "Next message", {timeout:2000})
    await hear(3, {inbox:{count:[1,0,0,0]}})
    await hear(2, {current:"one", draft:"Old words"})
    assert.equal(await page.textContent("#title"), "Harbour")
    assert.equal(await page.inputValue("#draft"), "Next message")
    assert.equal(await page.textContent("#note"), "Your last draft is in the Inbox.")
    if (process.env.NOVA_PICTURES) {
        mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
        await page.screenshot({path:join(process.env.NOVA_PICTURES, "recovered.png")})
    }
    await hear(4, {draft:"Next message"})
    await page.click("#send")
    assert.deepEqual((await sent()).slice(3), [
        {action:"edit", serial:4, thread:"two", was:"Another draft", text:"Next message"},
        {action:"send", serial:5, thread:"two", text:"Next message", ask:undefined}
    ])
    await hear(5, {draft:""})
    assert.equal(await page.inputValue("#draft"), "")

    const question = {text:"Which tide?", ask:"a", choices:["High", "Low"], notes:["", ""]}
    await hear(5, {rows:{...rows, fresh:[question]}})
    await page.getByRole("button", {name:"Low", exact:true}).click()
    await hear(6, {current:null, threads:[], rows:{...rows, gone:1}}, "This changed in the meantime. Review it again.")
    assert.equal(await page.isVisible("#list"), true)
    await page.click("#new")
    assert.deepEqual((await sent()).slice(5), [
        {action:"choose", serial:6, thread:"two", ask:"a", index:1},
        {action:"new", serial:7}
    ])

    // No Inbox on a guest phone. Words typed just after a multiple choice remain available to copy.
    await hear(7, {current:"room", threads:[{id:"room", name:"Pier"}], owner:false, room:"ask", inbox:null,
        rows:{...rows, fresh:[{...question, ask:"b", many:true}]}})
    await page.getByRole("checkbox", {name:"High"}).click()
    await page.getByRole("button", {name:"Submit", exact:true}).click()
    await page.fill("#draft", "At the pier")
    await hear(8, {current:null, threads:[], rows:{...rows, gone:1}}, "This changed in the meantime. Review it again.")
    assert.deepEqual((await sent()).slice(7), [{action:"picks", serial:8, thread:"room", ask:"b", picks:[0]}])
    const show = page.getByRole("button", {name:"View unsent draft"})
    await show.click()
    assert.equal(await page.textContent("#sheet .copy"), "At the pier")
    await page.keyboard.press("Escape")
    await show.click()
    await page.getByRole("button", {name:"Done", exact:true}).click()
    assert.equal(await show.count(), 0)
    assert.equal(await page.evaluate(() => phone.stopped), false)
    assert.deepEqual(errors, [])
})
