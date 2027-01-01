import {test} from "node:test"
import assert from "node:assert/strict"
import {Again, cut, happened, stands, reachWord} from "../web/again.mjs"

/** A clock that only goes when it is told to. */
function clock() {
    let now = 0, id = 0
    const all = new Map()
    return {
        waits: all,
        setTimeout(does, ms) { all.set(++id, [now + ms, does]); return id },
        clearTimeout(which) { all.delete(which) },
        goes(ms) {
            now += ms
            for (const [which, [at, does]] of [...all]) if (at <= now && all.delete(which)) does()
        },
    }
}

test("what was cut is tried again by itself, soon at first and then less often", () => {
    const time = clock(), again = new Again(time)
    let tries = 0
    const go = () => { tries++; again.waits(go, true) }
    again.waits(go, true)
    const came = []
    for (let second = 1; second <= 120; second++) {
        const before = tries
        time.goes(1000)
        if (tries > before) came.push(second)
    }
    assert.deepEqual(came, [2, 6, 14, 29, 59, 89, 119])
    // It worked, so the next cut begins from the start.
    again.end()
    assert.equal(time.waits.size, 0)
    again.waits(go, true)
    time.goes(2000)
    assert.equal(tries, 8)
})

test("without a line it waits for one and goes on at once when it is back", () => {
    const time = clock(), again = new Again(time)
    let tries = 0
    again.waits(() => tries++, false)
    time.goes(600_000)
    assert.deepEqual([tries, again.waiting], [0, true])
    assert.equal(again.now(), true)
    assert.deepEqual([tries, again.waiting], [1, false])
    // Nothing waits now, so whoever looks at the page starts nothing.
    assert.equal(again.now(), false)
    assert.equal(tries, 1)
})

test("somebody who looks does not wait for the clock, and it goes once", () => {
    const time = clock(), again = new Again(time)
    let tries = 0
    again.waits(() => tries++, true)
    again.now()
    time.goes(60_000)
    assert.equal(tries, 1)
    again.waits(() => tries++, true)
    again.end()
    time.goes(60_000)
    assert.deepEqual([tries, again.now()], [1, false], "another way was taken")
})

test("one short line says what happened and that Nova goes on by itself", () => {
    const all = [happened(false), happened(true, false), happened(true, true), happened(true)]
    assert.deepEqual(all, [
        "This phone is offline. Nova goes on when it is back.",
        "This phone can’t reach the relay. Nova tries again.",
        "The line was cut. Nova tries again.",
        "The line was cut. Nova tries again.",
    ])
    assert.ok(all.every(it => it.length <= 52 && !/[·–—]/.test(it)))
})

test("a phone without a net says that of itself, and calls no computer away", () => {
    assert.equal(stands(false, true, "Here"), "Offline")
    assert.equal(stands(false, true, undefined), "Offline")
    // What the computer said of itself before stays true.
    assert.equal(stands(false, true, "Away"), "Away")
    assert.equal(stands(true, false, "Here"), "Connecting", "an old picture after the phone woke")
    assert.deepEqual(["Here", "Away", "Connecting", undefined].map(it => stands(true, true, it)), ["Here", "Away", "Connecting", undefined])
})

test("of a computer that only does not answer the page does not say that it is away", () => {
    const all = [["Away", true], ["Away", false], ["Offline", true], ["Connecting", true], ["Here", false]]
    assert.deepEqual(all.map(it => reachWord(...it)), ["Not answering", "Away", "Offline", "Connecting", "Here"])
})

test("the key is held only as long as there is something to go on with", () => {
    const time = clock(), again = new Again(time)
    const request = {key:"the key"}
    const went = []
    again.request = request
    again.waits(() => went.push(again.request), true)
    again.now()
    assert.deepEqual(went, [request], "a cut line goes on with it")
    again.waits(() => went.push(again.request), true)
    again.end()
    time.goes(60000)
    assert.equal(again.request, undefined)
    assert.equal(went.length, 1)
})

test("only a cut line is tried again, and never a refusal or a program that does not run", () => {
    assert.ok(cut("cut") && cut(new TypeError("Failed to fetch")) && cut(new TypeError("Load failed")))
    for (const it of [null, undefined, "refused", Error("Nova cannot open the saved computers."),
                      new WebAssembly.CompileError("no"), new DOMException("no", "NotAllowedError")]) assert.ok(!cut(it), String(it))
})
