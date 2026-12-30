import {test} from "node:test"
import assert from "node:assert/strict"
import {restore, persist, write} from "../web/storage.mjs"

async function temporaryKey() {
    return crypto.subtle.generateKey({name:"AES-GCM", length:256}, false, ["encrypt","decrypt"])
}

test("the write waits for completion after the request succeeds", async () => {
    let transaction
    let requested = false
    let done = false
    const db = {
        transaction(name, mode, options) {
            assert.equal(mode, "readwrite")
            assert.equal(options.durability, "strict")
            return transaction = {objectStore() {
                return {put() {
                    requested = true
                    const request = {}
                    queueMicrotask(() => request.onsuccess?.())
                    return request
                }}
            }}
        },
    }
    const saved = write(db, [["draft", {}]]).then(() => done = true)
    await new Promise(resolve => setImmediate(resolve))
    assert.ok(requested)
    assert.equal(done, false)
    transaction.oncomplete()
    await saved
    assert.ok(done)
    const failed = write(db, [["draft", {}]])
    await new Promise(resolve => setImmediate(resolve))
    transaction.onabort()
    await assert.rejects(failed)
})

test("device and credential appear together, every draft is sealed and can be reopened", async () => {
    const key = await temporaryKey()
    const state = new Map()
    const profile = {version:1}
    const batches = []
    const commit = async changes => {
        batches.push(changes.map(([name]) => name))
        for (const [name, data] of changes) {
            if (data === undefined) state.delete(name)
            else state.set(name, structuredClone(data))
        }
    }
    const device = crypto.getRandomValues(new Uint8Array(64))
    const draft = new TextEncoder().encode("I am still writing")
    await persist(commit, key, profile, "device", device.slice())
    assert.deepEqual(batches, [["credential", "device"]])
    await persist(commit, key, profile, "desk/paper", draft.slice())
    for (const [name, body] of [["device", device], ["desk/paper", draft]]) {
        const sealed = state.get(name)
        assert.ok(sealed.data instanceof ArrayBuffer)
        assert.equal(Buffer.from(sealed.data).includes(body), false)
    }
    const saved = await restore(state, key)
    assert.deepEqual(saved.device, device)
    assert.deepEqual(saved.parts.get("paper"), draft)
    await assert.rejects(restore(state, await temporaryKey()))
    await persist(commit, key, profile, "desk/paper", undefined)
    const again = await restore(state, key)
    assert.equal(again.parts.size, 0)
    assert.deepEqual(again.device, device)
    assert.equal(state.size, 2)
})

test("a partial database is never treated as a new device", async () => {
    const key = await temporaryKey()
    const fresh = await restore(new Map(), key)
    assert.equal(fresh.device, undefined)
    assert.equal(fresh.parts.size, 0)
    for (const name of ["credential", "device", "desk/draft", "unrecognized"]) {
        await assert.rejects(restore(new Map([[name, {}]]), key))
    }
    const denied = async () => { throw Error("no space") }
    const scratch = crypto.getRandomValues(new Uint8Array(64))
    await assert.rejects(persist(denied, key, {}, "device", scratch))
    assert.ok(scratch.every(b => b === 0))
    const forbidden = async () => assert.fail("invalid write")
    await assert.rejects(persist(forbidden, key, {}, "device", undefined))
    await assert.rejects(persist(forbidden, key, {}, "credential", new Uint8Array(8)))
})
