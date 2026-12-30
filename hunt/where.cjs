// Where the page's time goes for each streamed piece: by trace event, and by function of the page.
const {open} = require("./bench.cjs")
;(async () => {
    const [sessions, talk, answer] = process.argv.slice(2, 5).map(Number)
    const it = await open({sessions, talk, answer, fast:true}, {cpu:6}), {cdp, page} = it
    await cdp.send("Profiler.enable"); await cdp.send("Profiler.setSamplingInterval", {interval:200})
    const sums = {}
    cdp.on("Tracing.dataCollected", ({value}) => { for (const e of value) if (e.ph === "X" && e.dur) { const s = sums[e.name] ??= [0, 0]; s[0] += e.dur / 1000; s[1]++ } })
    await cdp.send("Tracing.start", {transferMode:"ReportEvents", traceConfig:{includedCategories:["devtools.timeline", "blink"]}})
    await cdp.send("Profiler.start")
    for (let i = 0; i < 30; i++) await page.evaluate(what => one(what), {grow:"twenty letters more "})
    const {profile} = await cdp.send("Profiler.stop")
    const done = new Promise(r => cdp.once("Tracing.tracingComplete", r))
    await cdp.send("Tracing.end"); await done
    console.log("trace, ms for each of 30 pieces (with what is inside):")
    for (const [name, [ms, n]] of Object.entries(sums).sort((a, b) => b[1][0] - a[1][0]).slice(0, 22)) console.log("  ", name.padEnd(36), (ms / 30).toFixed(2), "x" + (n / 30).toFixed(1))
    const self = {}, dt = profile.timeDeltas, by = new Map(profile.nodes.map(n => [n.id, n]))
    profile.samples.forEach((id, i) => { const f = by.get(id).callFrame, k = `${f.functionName || "?"} ${f.url.split("/").pop()}:${f.lineNumber + 1}`; self[k] = (self[k] || 0) + dt[i] / 1000 })
    console.log("own time of functions:")
    for (const [k, ms] of Object.entries(self).sort((a, b) => b[1] - a[1]).filter(([k]) => !/idle|program/.test(k)).slice(0, 14)) console.log("  ", k.padEnd(44), (ms / 30).toFixed(2))
    await it.close()
})().catch(e => { console.error(e); process.exit(1) })
