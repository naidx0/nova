const {open, mid} = require("./bench.cjs")
const cpu = Number(process.env.CPU || 6)
const which = process.argv[2]
const about = (name, it) => {
    const t = it.first.log.find(x => "turn" in x), d = it.first.drawn[0]
    console.log(`== ${name}: init ${it.ready.init.toFixed(0)} first turn ${t.turn.toFixed(0)} parse ${t.parse.toFixed(0)} post ${t.post.toFixed(0)} bytes ${t.bytes} | page js ${d.js.toFixed(0)} layout ${d.layout.toFixed(0)} painted ${d.frame.toFixed(0)}`)
}
const mem = async it => { await it.cdp.send("HeapProfiler.collectGarbage"); return it.page.evaluate(() => (performance.memory.usedJSHeapSize / 1e6).toFixed(1) + " MB page heap, " + document.querySelectorAll("*").length + " nodes") }
;(async () => {
    if (which === "sessions") for (const sessions of [100, 2000, 20000]) {
        const it = await open({sessions, talk:40, answer:1000}, {cpu})
        about(sessions + " sessions", it)
        console.log("  worker spin", await it.page.evaluate(async () => { line.postMessage({spin:1}); return (await hear("spun")).spun.toFixed(0) }), "page spin", await it.page.evaluate(() => { const t = performance.now(); let x = 0; for (let i = 0; i < 2e7; i++) x += i % 7; return (performance.now() - t).toFixed(0) + (x ? "" : " ") }), await mem(it))
        await it.runs("talk: one fragment", {grow:"twenty letters more "})
        await it.runs("talk: step of another session", {step:1})
        await it.page.click("#back"); await it.page.waitForTimeout(800)
        console.log("  on", await it.page.evaluate(() => [document.getElementById("list").hidden, document.getElementById("sessions").childElementCount].join()))
        await it.runs("list: step of a session", {step:1})
        await it.runs("list: fragment in the talk behind", {grow:"twenty letters more "})
        console.log("  gone:", JSON.stringify(await it.page.evaluate(async () => { line.postMessage({bye:1}); return hear("bye") })))
        await it.close()
    }
    if (which === "talk") for (const talk of [100, 1000, 10000]) {
        const it = await open({sessions:100, talk, answer:1000}, {cpu})
        about(talk + " items", it)
        console.log("  ", await mem(it))
        await it.runs("one fragment", {grow:"twenty letters more "})
        await it.runs("step of another session", {step:1})
        await type(it)
        await scroll(it)
        await it.close()
    }
    if (which === "skips") for (const talk of [100, 1000]) for (const skips of [false, true]) {
        const it = await open({sessions:100, talk, answer:1000, fast:true, skips}, {cpu})
        about(`${talk} items, ${skips ? "CEILING: rows out of sight left out" : "page as today"}`, it)
        await it.runs("one fragment", {grow:"twenty letters more "})
        await type(it)
        await scroll(it)
        await it.close()
    }
    // An answer that comes: 20 pieces a second for 5 s, and each second one step of another session.
    if (which === "stream") for (const [sessions, talk, answer] of [[100, 100, 1000], [500, 100, 1000], [2000, 100, 1000], [100, 100, 20000]]) for (const fast of [false, true]) {
        const it = await open({sessions, talk, answer, fast}, {cpu})
        const ratio = Math.max(1, mid1(await it.page.evaluate(async () => {
            const all = []
            for (let n = 0; n < 5; n++) {
                const t = performance.now()
                let x = 0
                for (let i = 0; i < 2e7; i++) x += i % 7
                const p = performance.now() - t + x * 0
                line.postMessage({spin:1})
                all.push(p / (await hear("spun")).spun)
            }
            return all
        })))
        await it.take()
        const before = await metrics(it)
        const sent = await it.page.evaluate(async ratio => {
            line.postMessage({slow:ratio})
            const sent = [], t0 = performance.now()
            for (let i = 0; i < 100; i++) {
                line.postMessage({grow:"twenty letters more "}); sent.push(performance.timeOrigin + performance.now())
                if (i % 20 === 10) line.postMessage({step:1})
                await new Promise(r => setTimeout(r, Math.max(0, t0 + (i + 1) * 50 - performance.now())))
            }
            await new Promise(r => setTimeout(r, 1500))
            return sent
        }, ratio)
        const {log, drawn, busy} = await it.take(), after = await metrics(it)
        const lag = sent.map((at, n) => (drawn.find(d => d.upto > n)?.at ?? NaN) - at), s = lag.filter(Number.isFinite).sort((a, b) => a - b)
        console.log(`${sessions} sessions, talk ${talk}, answer ${answer}, ${fast ? "CEILING" : "today  "}: worker ${ratio.toFixed(1)}x slower; piece to picture ${mid(lag)} ms, 19 of 20 within ${s[Math.floor(s.length * .95)].toFixed(0)}; ${drawn.length} pictures in 5 s; worker busy ${(busy / 50).toFixed(0)} %, page ${((after - before) * 1000 / 50).toFixed(0)} %`)
        await it.close()
    }
    if (which === "answer") for (const fast of [false, true]) for (const answer of [1000, 10000, 50000]) {
        const it = await open({sessions:100, talk:40, answer, fast}, {cpu})
        about((fast ? "CEILING, " : "") + "answer of " + answer, it)
        await it.runs("one fragment", {grow:"twenty letters more "})
        await it.close()
    }
})().catch(e => { console.error(e); process.exit(1) })
const mid1 = all => all.sort((a, b) => a - b)[all.length >> 1]
const metrics = async it => { await it.cdp.send("Performance.enable"); return (await it.cdp.send("Performance.getMetrics")).metrics.find(m => m.name === "TaskDuration").value }
async function type(it) {
    await it.page.focus("#draft")
    await it.take()
    const all = await it.page.evaluate(async () => {
        const draft = document.getElementById("draft"), all = []
        for (let i = 0; i < 7; i++) {
            const t = performance.now()
            draft.setRangeText("a", draft.value.length, draft.value.length, "end")
            draft.dispatchEvent(new Event("input"))
            document.body.offsetHeight
            const js = performance.now() - t
            await new Promise(r => setTimeout(r, 900))
            all.push(js)
        }
        return all
    })
    const {log, drawn} = await it.take()
    console.log(`  one letter in the box: page ${mid(all)}, then worker turn ${mid(log.filter(x => "turn" in x).map(x => x.turn))}, page js ${mid(drawn.map(x => x.js))} painted ${mid(drawn.map(x => x.frame))}`)
}
async function scroll(it) {
    const all = await it.page.evaluate(async () => {
        const list = document.getElementById("history"), all = []
        let last = await new Promise(requestAnimationFrame)
        for (let i = 0; i < 60; i++) { list.scrollTop -= 60; const now = await new Promise(requestAnimationFrame); all.push(now - last); last = now }
        return all
    })
    console.log("  scrolling, a frame:", mid(all), "over 34 ms:", all.filter(x => x > 34).length, "of 60")
}
