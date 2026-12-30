// The list as it is put away when the line is lost: sealed and written as in vault.mjs and storage.mjs.
const {chromium} = require("playwright"), {mid} = require("./bench.cjs")
;(async () => {
    const {serve} = await import("./server.mjs"), server = await serve(process.env.ROOT, {}), browser = await chromium.launch(), page = await browser.newPage()
    await page.goto(server.url + "bench.json")
    await (await page.context().newCDPSession(page)).send("Emulation.setCPUThrottlingRate", {rate:6})
    for (const [sessions, bytes] of [[100, 44569], [2000, 739259], [20000, 7339059]]) {
        const [seal, put] = await page.evaluate(async bytes => {
            const {seal} = await import("/vault.mjs"), {database, write} = await import("/storage.mjs"), db = await database(), a = [], b = []
            const key = await crypto.subtle.generateKey({name:"AES-GCM", length:256}, false, ["encrypt", "decrypt"])
            for (let i = 0; i < 7; i++) {
                const t = performance.now(), it = await seal(key, "desk/host", new Uint8Array(bytes)), t1 = performance.now()
                await write(db, [["desk/host", it]])
                a.push(t1 - t); b.push(performance.now() - t1)
            }
            return [a, b]
        }, bytes)
        console.log(`${sessions} sessions, ${bytes} bytes: sealed ${mid(seal)} ms, written ${mid(put)} ms`)
    }
    await browser.close(); server.close()
})().catch(e => { console.error(e); process.exit(1) })
