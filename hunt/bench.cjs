const {chromium} = require("playwright")
const mid = all => { const s = all.filter(Number.isFinite).sort((a, b) => a - b); return s.length ? `${s[s.length >> 1].toFixed(1)} (${s[0].toFixed(1)}..${s.at(-1).toFixed(1)})` : "-" }
module.exports.mid = mid
module.exports.open = async function (cfg, {cpu = 6, root = process.env.ROOT} = {}) {
    const {serve} = await import("./server.mjs")
    const server = await serve(root, cfg), browser = await chromium.launch({args:["--enable-precise-memory-info"]})
    const context = await browser.newContext({viewport:{width:390, height:844}, isMobile:true, hasTouch:true, deviceScaleFactor:3, serviceWorkers:"block"})
    const page = await context.newPage(), cdp = await context.newCDPSession(page)
    page.on("console", m => m.type() === "error" && console.log("!!", m.text()))
    page.on("pageerror", e => console.log("!!", e.message))
    await page.addInitScript(() => {
        window.drawn = []
        const Real = Worker
        window.Worker = class extends Real {
            set onmessage(tell) {
                super.onmessage = event => {
                    const t0 = performance.now()
                    tell(event)
                    const t1 = performance.now()
                    // As the browser would do before the next picture: styles and places.
                    document.body.offsetHeight
                    const t2 = performance.now()
                    requestAnimationFrame(() => setTimeout(() => drawn.push({upto:event.data?.upto, at:performance.timeOrigin + performance.now(), js:t1 - t0, layout:t2 - t1, frame:performance.now() - t0})))
                }
            }
        }
        window.line = new BroadcastChannel("bench")
        window.heard = []
        line.onmessage = ({data}) => heard.push(data)
        window.hear = async key => { for (;;) { const at = heard.findIndex(it => key in it); if (at >= 0) return heard.splice(at, 1)[0]; await new Promise(r => setTimeout(r, 4)) } }
        window.one = async what => { heard.length = 0; line.postMessage(what); await hear("drawn"); await new Promise(r => requestAnimationFrame(() => setTimeout(r, 30))) }
    })
    if (cpu > 1) {
        // Chromium slows only the page. The worker runs at full speed: say so with its numbers.
        await cdp.send("Emulation.setCPUThrottlingRate", {rate:cpu})
    }
    await page.goto(server.url)
    await page.waitForFunction(() => !document.getElementById("connect").disabled)
    await page.fill("#link", "x")
    await page.fill("#digits", "123456")
    const began = Date.now()
    await page.click("#connect")
    const ready = await page.evaluate(() => hear("ready"))
    await page.waitForFunction(() => !document.querySelector("main").hidden && drawn.length, null, {timeout:200000})
    ready.shown = Date.now() - began
    await page.waitForTimeout(500)
    const take = () => page.evaluate(async () => { heard.length = 0; line.postMessage({log:1}); const {log, busy} = await hear("log"); return {busy, log, drawn:drawn.splice(0)} })
    const first = await take()
    const runs = async (name, what, times = 7) => {
        await take()
        for (let i = 0; i < times; i++) await page.evaluate(what => one(what), what)
        const {log, drawn} = await take(), turns = log.filter(it => "turn" in it)
        const of = (all, key) => mid(all.map(it => it[key]))
        console.log(`  ${name.padEnd(34)} worker: turn ${of(turns, "turn")} parse ${of(turns, "parse")} post ${of(turns, "post")} bytes ${of(turns, "bytes")} | page: js ${of(drawn, "js")} layout ${of(drawn, "layout")} painted ${of(drawn, "frame")}`)
    }
    return {page, cdp, ready, first, runs, take, close:async () => { await browser.close(); server.close() }}
}
