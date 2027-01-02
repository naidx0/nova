// What the page says and takes while the line to the computer is made. The real client, with a worker that is only made up.
const {strict:assert} = require("node:assert")
const {existsSync, readFileSync, mkdirSync} = require("node:fs")
const {join, resolve} = require("node:path")
const {test, before, after} = require("node:test")
const {chromium} = require("playwright")
const root = resolve(__dirname, "../../..")
let browser
before(async () => { browser = await chromium.launch({executablePath:process.env.CHROMIUM}) })
after(async () => browser?.close())

const CANNOT = "Can’t connect right now."
const said = {id:"1", text:"The signs are up.", md:true}
const view = more => ({current:"one", draft:"", rows:{from:0, gone:0, fresh:[said]}, computer:"Desk", owner:true, reach:"Here",
    threads:[{id:"one", name:"River"}], others:[], settled:[], inbox:{count:[0, 0, 0, 0], rows:[], works:[], learned:[], done:[]}, ...more})

/** The page once it opened. Its clock goes when it is told to. */
async function opens(t, first) {
    const page = await browser.newPage({viewport:{width:390, height:844}, isMobile:true, hasTouch:true, serviceWorkers:"block", deviceScaleFactor:2})
    t.after(() => page.close())
    page.setDefaultTimeout(4000)
    await page.route("**/*", route => {
        const path = new URL(route.request().url()).pathname.slice(1) || "index.html"
        const js = body => route.fulfill({contentType:"text/javascript", body})
        if (path === "vault.mjs") return js("export function unlock(){return {}} export function open(){} export function seal(){}")
        if (path === "dots.mjs") {
            const drawings = ["mark", "icons"].map(it => readFileSync(join(root, "docs/ideas/third", it + ".js"), "utf8"))
            return js(drawings.join("\n") + "\nexport {ICONS,mark}; export const MAKERS={'':''}")
        }
        const file = [join(root, "crates/nova-road/web", path), join(root, "assets", path), join(root, "assets/fonts", path),
            ...["own", "carbon", "material"].map(kit => join(root, "window/icons", kit, path.split("/").pop()))].find(existsSync)
        return file ? route.fulfill({path:file}) : route.abort()
    })
    await page.addInitScript(() => {
        window.Worker = class {
            constructor() { window.phone = this }
            sent = []
            wake = 0
            // It says with each view since which waking of the page it heard the computer.
            postMessage(message) {
                if (message?.serial) this.sent.push(message)
                this.wake = message?.attention?.wake ?? this.wake
            }
            terminate() {}
        }
    })
    page.on("console", message => { if (message.type() === "error") console.log(message.text()) })
    await page.clock.install()
    await page.goto("http://localhost/")
    await page.fill("#link", "invitation")
    await page.fill("#digits", "123456")
    await page.click("#connect")
    await page.waitForFunction(() => window.phone?.onmessage != null)
    const tells = data => page.evaluate(data => phone.onmessage({data}), data)
    const hear = view => page.evaluate(view => phone.onmessage({data:{ack:phone.sent.at(-1)?.serial ?? 0, view, awake:phone.wake, words:{}}}), view)
    await tells({connected:false})
    await hear(first)
    return {page, tells, hear, notice:() => page.textContent("#notice"), sent:() => page.evaluate(() => phone.sent.filter(it => it.action !== "prints"))}
}
async function shot(page, name) {
    if (!process.env.NOVA_PICTURES) return
    mkdirSync(process.env.NOVA_PICTURES, {recursive:true})
    await page.screenshot({path:join(process.env.NOVA_PICTURES, name + ".png")})
}

test("a net that keeps the phone from the relay is named after some seconds, and no longer than it lasts", async t => {
    const {page, tells, hear, notice} = await opens(t, view({reach:"Connecting"}))
    await page.clock.runFor(1000)
    assert.equal(await notice(), "", "a line that comes at once needs no words")
    await page.clock.runFor(5000)
    assert.equal(await notice(), CANNOT + " Messages will be sent when it's back online.")
    await shot(page, "cannot-reach")
    await tells({connected:true})
    assert.equal(await notice(), "", "the relay is there again")
    await hear({reach:"Here"})
    await tells({connected:false, lost:true})
    await hear({reach:"Connecting"})
    await page.clock.runFor(1000)
    assert.equal(await notice(), "", "the next time it begins anew")
    await page.clock.runFor(5000)
    assert.equal(await notice(), CANNOT + " Messages will be sent when it's back online.")
})

test("over saved messages it says so as well", async t => {
    const {page, notice} = await opens(t, view({reach:"Connecting", saved:true}))
    assert.equal(await notice(), "Saved messages. Waiting for your computer.")
    await page.clock.runFor(6000)
    assert.equal(await notice(), "Saved messages. " + CANNOT)
})

test("a line that is only slow is not called a relay out of reach", async t => {
    const {page, tells, notice} = await opens(t, view({reach:"Connecting"}))
    await tells({connected:true})
    await page.clock.runFor(60_000)
    assert.equal(await notice(), "")
})

test("a guest reads the same and can leave then", async t => {
    const {page, notice, sent} = await opens(t, view({reach:"Connecting", owner:false, inbox:null, room:"write", guest:true, unsent:0,
        people:[{name:"Ada", role:"owner"}, {name:"Ben", role:"write", me:true}]}))
    await page.click("#people")
    assert.equal(await page.isDisabled("#leaveRoom"), true, "it may be there in a moment")
    await page.clock.runFor(6000)
    assert.equal(await notice(), CANNOT)
    assert.equal(await page.textContent("#roomNote"), "Leave to remove this session from your phone.")
    await shot(page, "guest-cannot-reach")
    await page.click("#leaveRoom")
    assert.deepEqual((await sent()).map(it => it.action), ["leave"])
})

const answer = (n, words, more) => ({n, words, ...more})
const asks = {at:"a", seen:"s", who:"River", what:"Merge it?", about:"", then:0, short:[], notice:{sign:"asks", who:"River", place:"", then:0, what:"Merge it?", more:"",
    answers:[answer(0, "Merge", {main:true}), answer(1, "Say why", {writes:["Because", "Send"]}), answer(2, "Delete", {final:true})]}}
const inbox = {count:[1, 0, 0, 0], rows:[asks], works:[], learned:[], done:[]}

test("a question in the Inbox does not stop the page", async t => {
    const {page, hear} = await opens(t, view({inbox}))
    await page.click("#centre")
    await hear({inbox:{...inbox, count:[2, 0, 0, 0]}})
    assert.equal(await page.textContent("#error"), "")
    assert.equal(await page.getByRole("button", {name:"Merge", exact:true}).isEnabled(), true)
})

test("the Inbox takes answers only while the computer is there, as the talk does", async t => {
    const {page, hear, sent} = await opens(t, view({inbox}))
    await page.click("#centre")
    await page.clock.runFor(1000)
    const taps = name => page.getByRole("button", {name, exact:true}).tap({timeout:500}).then(() => true, () => false)
    for (const reach of ["Connecting", "Away"]) {
        await hear({reach})
        assert.equal(await taps("Merge"), false, reach)
        await shot(page, "inbox-" + reach)
    }
    assert.deepEqual(await sent(), [])
    // A sheet that was open already lies over the page, and its button goes with the line as well.
    for (const [opens, goes] of [["Say why", "Send"], ["Delete", "Delete"]]) {
        await hear({reach:"Here"})
        assert.equal(await taps(opens), true)
        await page.clock.runFor(1000)
        const button = page.locator("#sheet").getByRole("button", {name:goes, exact:true, includeHidden:true})
        await hear({reach:"Connecting"})
        assert.equal(await button.tap({timeout:500}).then(() => true, () => false), false, goes)
        await shot(page, "sheet-" + goes)
        await hear({reach:"Here"})
        assert.deepEqual(await sent(), [])
        assert.equal(await button.isEnabled(), true)
        await page.keyboard.press("Escape")
        await page.clock.runFor(1000)
    }
    assert.equal(await taps("Merge"), true)
    assert.deepEqual((await sent()).map(it => [it.action, it.button]), [["press", 0]])
})
