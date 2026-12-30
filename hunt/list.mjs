// The first list on its way: how many bytes come before the newest sessions, in the order and the frames of `say_rows` in
// nova-host (oldest change first, 200 a frame), and what packing would give. Needs no build. node hunt/list.mjs
import {deflateRawSync, brotliCompressSync, constants} from "node:zlib"
import {randomBytes} from "node:crypto"
const id = () => { const h = randomBytes(16).toString("hex"); return `${h.slice(0, 8)}-${h.slice(8, 12)}-7${h.slice(13, 16)}-${h.slice(16, 20)}-${h.slice(20)}` }
const words = "make the upload page work on small phones fix a test that fails when nobody looks read what changed since last week and say why search for the slow query in orders write a page about prices tidy the list of folders".split(" ")
const some = n => Array.from({length:n}, () => words[randomBytes(1)[0] % words.length]).join(" ")
const T = 1790000000000, spaces = Array.from({length:50}, id)
// `stretches`: a thing keeps up to sixty recent times of work.
const thing = (at, stretches) => ({thing:{id:id(), rev:at + 1, workspace:spaces[at % 50], kind:{thread:{pick:{agent:"claude", model:"opus", effort:null}}}, name:some(7), line:some(9), mark:"seen", settled:true, made:T + at * 60000, touched:T + at * 60000,
    ...stretches ? {times:{last:Array.from({length:stretches}, (_, i) => ({from:T + at * 60000 + i * 9137, until:T + at * 60000 + i * 9137 + 4211, waits:false}))}} : {}}})
for (const sessions of [100, 500, 2000]) for (const stretches of [0, 8]) {
    const rows = Array.from({length:sessions}, (_, at) => thing(at, stretches)), frames = []
    for (let i = 0; i < rows.length; i += 200) frames.push(Buffer.from(JSON.stringify({rows:{rev:1, rows:rows.slice(i, i + 200), anew:!i}})))
    const all = frames.reduce((a, b) => a + b.length, 0), newest = Buffer.byteLength(JSON.stringify(rows.slice(-20)))
    const alone = frames.reduce((a, b) => a + deflateRawSync(b).length, 0), br = frames.reduce((a, b) => a + brotliCompressSync(b, {params:{[constants.BROTLI_PARAM_QUALITY]:5}}).length, 0)
    const s = n => (n / 50000).toFixed(1) + " s"
    console.log(`${sessions} sessions, ${stretches} times each: ${all} bytes, ${s(all)} at 50 kB/s; the newest 20 begin after ${all - newest}, alone they are ${newest} (${s(newest)}), ${(all / newest).toFixed(0)}x; packed frame by frame ${alone} (${(all / alone).toFixed(1)}x), brotli ${(all / br).toFixed(1)}x`)
}
