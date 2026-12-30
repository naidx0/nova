import {test} from "node:test"
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"

// It stays in `client.mjs`: after an update a file of the page can be older than another one for a while, and an import that
// is not there ends the page.
const source = readFileSync(new URL("../web/client.mjs", import.meta.url), "utf8")
const hears = new Function(source.match(/function hears\(view, changes\) \{[\s\S]*?\n\}/)[0] + "\nreturn hears")()

test("the page puts what changed into its lists", () => {
    let view = hears(undefined, {rows:{from:0, gone:0, fresh:["a"]}, threads:{from:0, gone:0, fresh:[1, 2, 3]}, draft:"x"})
    assert.deepEqual(view, {rows:["a"], threads:[1, 2, 3], draft:"x"})
    const before = view
    view = hears(view, {threads:{from:1, gone:1, fresh:[7, 8]}})
    assert.deepEqual(view, {rows:["a"], threads:[1, 7, 8, 3], draft:"x"})
    assert.deepEqual(before.threads, [1, 2, 3])
    assert.equal(view.rows, before.rows)
    assert.deepEqual(hears(view, {rows:{from:0, gone:1, fresh:[]}}).rows, [])
})

test("a worker from before an update sends all sessions, and a new one asks whether the page can take a part", () => {
    const view = hears({threads:[1, 2, 3], rows:[]}, {threads:[4, 5]})
    assert.deepEqual(view.threads, [4, 5])
    assert.match(source, /worker\.postMessage\(\{[^}]*splices:true/)
    assert.match(readFileSync(new URL("../web/worker.mjs", import.meta.url), "utf8"), /begin\([^)]*data\.splices\)/)
})
