// The phone's engine in the page itself and not in a worker, because Chromium slows only a page. So these are slowed for real.
// node hunt/wasm.cjs <sessions> <talk> <answer> [slower]
const {chromium} = require("playwright"), {mid} = require("./bench.cjs")
const [sessions, talk, answer] = process.argv.slice(2, 5).map(Number), rate = Number(process.argv[5] || 6)
;(async () => {
    const {serve} = await import("./server.mjs")
    const server = await serve(process.env.ROOT, {}), browser = await chromium.launch(), page = await browser.newPage()
    await page.goto(server.url + "bench.json")
    const cdp = await page.context().newCDPSession(page)
    if (rate > 1) await cdp.send("Emulation.setCPUThrottlingRate", {rate})
    const it = await page.evaluate(async ([sessions, talk, answer]) => {
        const out = {}, time = (name, does) => { const t = performance.now(), it = does(); (out[name] ??= []).push(performance.now() - t); return it }
        let x = 0
        for (let i = 0; i < 5; i++) time("spin", () => { for (let i = 0; i < 2e7; i++) x += i % 7 })
        const {default:init, Bench} = await import("/pkg/nova_road.js"), t = performance.now(), wasm = await init()
        out.init = [performance.now() - t]
        const before = wasm.memory.buffer.byteLength, b = time("made", () => new Bench(sessions, talk, answer))
        const first = time("first turn", () => b.turn())
        out["first bytes"] = [first.length]
        const does = {piece:() => b.grow("twenty letters more "), step:() => b.step(), letter:() => b.letter()}
        for (const [name, act] of Object.entries(does)) {
            act(); b.turn()
            for (let i = 0; i < 5; i++) {
                const json = time(name + " turn", () => { act(); return b.turn() }), picture = time(name + " parse", () => JSON.parse(json))
                time(name + " clone", () => structuredClone(picture))
                ;(out[name + " bytes"] ??= []).push(json.length)
            }
        }
        for (const [n, name, act] of [[0, "piece, its row", does.piece], [1, "piece, its last part", does.piece], [2, "step, its line", does.step]])
            for (let i = 0; i < 5; i++) {
                // The slowing comes in slices of some ms, so many at once and then divided.
                const t = performance.now()
                for (let j = 0; j < 20; j++) { act(); JSON.parse(b.quick(n)) }
                (out["CEILING " + name] ??= []).push((performance.now() - t) / 20)
            }
        time("gone", () => b.bye())
        out["wasm MB"] = [before / 1e6, wasm.memory.buffer.byteLength / 1e6]
        return out
    }, [sessions, talk, answer])
    console.log(`== ${sessions} sessions, talk ${talk}, answer ${answer}, CPU slowed ${rate}x`)
    for (const [name, all] of Object.entries(it)) console.log("  ", name.padEnd(32), mid(all))
    await browser.close(); server.close()
})().catch(e => { console.error(e); process.exit(1) })
