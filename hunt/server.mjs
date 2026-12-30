import http from "node:http"
import {readFileSync, existsSync} from "node:fs"
import {gzipSync} from "node:zlib"
import {join, extname} from "node:path"
const kinds = {".mjs":"text/javascript", ".js":"text/javascript", ".html":"text/html", ".css":"text/css", ".wasm":"application/wasm", ".svg":"image/svg+xml", ".json":"application/json", ".webmanifest":"application/manifest+json", ".woff2":"font/woff2", ".png":"image/png"}
export function serve(root, cfg, real) {
    const cache = new Map(), asked = []
    const get = path => {
        if (path === "bench.json") return Buffer.from(JSON.stringify(cfg))
        if (!real && path === "worker.mjs") return readFileSync(new URL("bench.worker.mjs", import.meta.url))
        if (path === "vault.mjs") return Buffer.from(readFileSync(join(root, path), "utf8").replace("export async function unlock(", `export async function unlock() { return {profile:{version:1}, key:await crypto.subtle.generateKey({name:"AES-GCM", length:256}, false, ["encrypt", "decrypt"])} }\nasync function unlock_(`))
        const file = join(root, path)
        // The ceiling: the browser leaves out what is not in sight.
        if (cfg.skips && path === "style.css") return Buffer.concat([readFileSync(file), Buffer.from("\n#history>*{content-visibility:auto;contain-intrinsic-size:auto 80px}\n")])
        // The ceiling: the page puts single lines and the last part of an answer in their places.
        if (cfg.fast && path === "client.mjs") return Buffer.from(readFileSync(file, "utf8").replace("if (changes.rows) {", `if (changes.threads?.fresh) {
            const threads = [...received.threads]
            threads.splice(changes.threads.from, changes.threads.gone, ...changes.threads.fresh)
            changes.threads = threads
        }
        if (changes.tail) {
            const rows = [...received.rows], last = rows.at(-1)
            rows[rows.length - 1] = {...last, html:[...last.html.slice(0, -changes.tail.html.length), ...changes.tail.html]}
            changes.rows = rows
            delete changes.tail
        } else if (changes.rows) {`))
        return existsSync(file) ? readFileSync(file) : null
    }
    const server = http.createServer((req, res) => {
        const path = new URL(req.url, "http://x").pathname.slice(1) || "index.html", raw = get(path)
        if (!raw) { res.writeHead(404); return res.end() }
        const ext = extname(path), zip = ![".woff2", ".png"].includes(ext)
        let body = raw
        if (zip) { if (!cache.has(path)) cache.set(path, gzipSync(raw, {level:9})); body = cache.get(path) }
        asked.push([path, body.length, performance.now()])
        res.writeHead(200, {"content-type":kinds[ext] || "text/plain", ...zip ? {"content-encoding":"gzip"} : {}, "content-length":body.length, "cache-control":"max-age=600"})
        res.end(body)
    })
    return new Promise(done => server.listen(0, "127.0.0.1", () => done({url:`http://localhost:${server.address().port}/`, asked, close:() => server.close()})))
}
