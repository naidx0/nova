import {test} from "node:test"
import assert from "node:assert/strict"
import {inherited} from "../web/home.mjs"

Object.defineProperty(globalThis, "navigator", {value:{standalone:true}})
const next = () => new Promise(resolve => setImmediate(resolve))

for (const when of ["pending", "slow", "silent"]) {
    test(`a ${when} worker registration leaves Connect available after two seconds`, async t => {
        t.mock.timers.enable({apis:["setTimeout"]})
        let register, asked = 0, done = false
        const worker = {postMessage() { asked++ }}
        const registration = new Promise(resolve => register = () => resolve({active:worker}))
        const lookup = inherited(registration).then(result => {
            assert.equal(result, undefined)
            done = true
        })
        t.after(async () => {
            t.mock.timers.tick(5000)
            await next()
        })
        if (when === "silent") register()
        await next()
        t.mock.timers.tick(1900)
        if (when === "slow") register()
        await next()
        t.mock.timers.tick(99)
        await next()
        assert.equal(done, false)
        t.mock.timers.tick(1)
        await next()
        assert.equal(done, true)
        await lookup
        register()
        await next()
        assert.equal(asked, when === "pending" ? 0 : 1)
    })
}

test("a worker can still return the saved installation and an absent one holds nothing up", async () => {
    assert.equal(await inherited(undefined), undefined)
    const waiting = {postMessage(what, [port]) {
        assert.equal(what, "home")
        port.postMessage([4, 32, 12, 17].map(n => btoa("a".repeat(n))).join("."))
        port.close()
    }}
    const entry = await inherited(Promise.resolve({waiting}))
    assert.equal(entry.profile.id.byteLength, 4)
    assert.equal(entry.sealed.data.byteLength, 17)
})
