// First visit and later ones over a slow line. The real pieces of the page, the worker with made-up data.
const {chromium} = require("playwright")
const lines = {"slow 3G":{latency:2000, downloadThroughput:50000, uploadThroughput:50000}, "slow 4G (fast 3G)":{latency:562, downloadThroughput:180000, uploadThroughput:84000}}
;(async () => {
    const {serve} = await import("./server.mjs")
    for (const [name, line] of Object.entries(lines).filter(([name]) => !process.argv[2] || name.includes(process.argv[2]))) for (const sw of process.argv[3] ? [process.argv[3]] : ["block", "allow"]) {
        const server = await serve(process.env.ROOT, {sessions:200, talk:40, answer:1000}), browser = await chromium.launch()
        const context = await browser.newContext({viewport:{width:390, height:844}, isMobile:true, serviceWorkers:sw})
        const page = await context.newPage(), cdp = await context.newCDPSession(page)
        const set = (c, l) => c.send("Network.enable").then(() => c.send("Network.emulateNetworkConditions", {offline:false, ...l}))
        await set(cdp, line)
        cdp.on("Target.attachedToTarget", async ({sessionId}) => {
            let n = 0
            for (const [method, params] of [["Network.enable", {}], ["Network.emulateNetworkConditions", {offline:false, ...line}], ["Runtime.runIfWaitingForDebugger", {}]])
                await cdp.send("Target.sendMessageToTarget", {sessionId, message:JSON.stringify({id:++n, method, params})}).catch(() => {})
        })
        await cdp.send("Target.setAutoAttach", {autoAttach:true, waitForDebuggerOnStart:true, flatten:false})
        const t0 = Date.now()
        page.goto(server.url).catch(() => {})
        await page.waitForSelector("#pair", {state:"visible", timeout:200000})
        const seen = Date.now() - t0
        await page.waitForFunction(() => !document.getElementById("connect").disabled, null, {timeout:200000})
        const usable = Date.now() - t0
        const waves = server.asked.map(([p, n, t]) => [p, n, Math.round(t - server.asked[0][2])])
        await page.fill("#link", "x"); await page.fill("#digits", "123456")
        const t1 = Date.now()
        await page.click("#connect")
        await page.waitForFunction(() => !document.querySelector("main").hidden, null, {timeout:300000})
        console.log(`${name}, service worker ${sw}: form seen ${seen}, usable ${usable}, press to first picture ${Date.now() - t1} ms; requests until usable ${waves.length}, in all ${server.asked.length}, ${server.asked.reduce((a, b) => a + b[1], 0)} bytes`)
        if (sw === "block") console.log("   ", waves.map(w => w[0] + "@" + w[2]).join(" "))
        console.log("    asked more than once:", Object.entries(Object.groupBy(server.asked, a => a[0])).filter(([, all]) => all.length > 1).map(([p, all]) => `${p} x${all.length} (${all[0][1]})`).join(", ") || "nothing")
        await browser.close(); server.close()
    }
})()
