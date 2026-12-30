import {test} from "node:test"
import assert from "node:assert/strict"
import {persist} from "../web/storage.mjs"
import {computer} from "../web/computers.mjs"

const bytes = text => new TextEncoder().encode(text)

async function home() {
    const key = await crypto.subtle.generateKey({name:"AES-GCM", length:256}, false, ["encrypt", "decrypt"])
    const profile = {version:1}
    const records = new Map()
    const commit = async changes => {
        for (const [name, value] of changes) {
            if (value === undefined) records.delete(name)
            else records.set(name, structuredClone(value))
        }
    }
    // A saved computer from before the list existed.
    await persist(commit, key, profile, "device", bytes("first device"))
    await persist(commit, key, profile, "desk/draft", bytes("first words"))
    return {records, open:(add = false, write = commit, selected) => computer(records, key, profile, add, write, selected)}
}

test("each scanned computer keeps its own device, draft and reading copy behind one unlock", async () => {
    const {records, open} = await home()
    const first = await open()
    assert.deepEqual(first.saved.device, bytes("first device"))
    await first.keep("desk/last-page", bytes("first page"))
    await first.name("Harbour")
    assert.deepEqual(first.others(), [])
    const second = await open(true)
    assert.equal(second.saved.device, undefined)
    assert.equal(second.saved.parts.size, 0)
    await second.keep("device", bytes("second device"))
    await second.keep("desk/draft", bytes("second words"))
    await second.name("Beacon")
    const again = await open()
    assert.deepEqual(again.saved.device, bytes("second device"))
    assert.deepEqual(again.saved.parts.get("draft"), bytes("second words"))
    assert.equal(again.saved.parts.has("last-page"), false)
    assert.deepEqual(again.others(), [{id:0, name:"Harbour"}])
    await assert.rejects(again.choose(9))
    await again.choose(0)
    const returned = await open()
    assert.deepEqual(returned.saved.device, bytes("first device"))
    assert.deepEqual(returned.saved.parts.get("draft"), bytes("first words"))
    assert.deepEqual(returned.saved.parts.get("last-page"), bytes("first page"))
    assert.deepEqual(returned.others(), [{id:1, name:"Beacon"}])
    for (const [name, value] of records) {
        assert.doesNotMatch(name, /Harbour|Beacon|first words|second words/)
        if (name !== "credential") assert.ok(value.data instanceof ArrayBuffer)
    }
})

test("a cancelled or aborted addition leaves the original computer selected and usable", async () => {
    const {records, open} = await home()
    const before = structuredClone(records)
    const attempt = await open(true, async () => { throw Error("stopped") })
    assert.deepEqual(records, before)
    const words = bytes("second")
    await assert.rejects(attempt.keep("device", words))
    assert.ok(words.every(byte => !byte))
    assert.deepEqual(records, before)
    assert.deepEqual((await open()).saved.parts.get("draft"), bytes("first words"))
})

test("a piece from another computer cannot be read as this computer's draft", async () => {
    const {records, open} = await home()
    const second = await open(true)
    await second.keep("device", bytes("second device"))
    await second.keep("desk/draft", bytes("second words"))
    const other = [...records.keys()].find(name => name !== "desk/draft" && name.endsWith("desk/draft"))
    assert.ok(other)
    records.set(other, records.get("desk/draft"))
    await assert.rejects(open())
    records.delete("device")
    await assert.rejects(open(true))
})

test("an unreadable original device blocks an addition before the first list is made", async () => {
    const {records, open} = await home()
    records.set("device", {iv:new Uint8Array(12), data:new ArrayBuffer(0)})
    const before = structuredClone(records)
    await assert.rejects(open())
    await assert.rejects(open(true))
    assert.deepEqual(records, before)
})

test("two computers with the same name can still be chosen separately", async () => {
    const {open} = await home()
    await (await open()).name("Beacon")
    const second = await open(true)
    await second.keep("device", bytes("other device"))
    await second.name("Beacon")
    assert.deepEqual(second.others(), [{id:0, name:"Beacon (1)"}])
    await second.choose(0)
    const first = await open()
    assert.deepEqual(first.others(), [{id:1, name:"Beacon (2)"}])
    assert.deepEqual(first.saved.device, bytes("first device"))
})

test("each computer has its own sign and one that is called like another a name of its own", async () => {
    const {open} = await home()
    const first = await open()
    await first.name("Beacon", "mini")
    assert.equal(first.called(), "Beacon", "there is only one")
    const second = await open(true)
    await second.keep("device", bytes("other device"))
    await second.name("Beacon", "macbook")
    assert.deepEqual([second.called(), second.others()], ["Beacon (2)", [{id:0, name:"Beacon (1)", made:"mini"}]])
    await second.choose(0)
    const again = await open()
    assert.deepEqual([again.called(), again.others()], ["Beacon (1)", [{id:1, name:"Beacon (2)", made:"macbook"}]])
    // What it is can become known later, when there is a newer Nova on it.
    await again.name("Beacon", "studio")
    assert.deepEqual((await open(false, undefined, 1)).others(), [{id:0, name:"Beacon (1)", made:"studio"}])
    // A third one in the place of one that went away does not have its sign.
    await (await open(false, undefined, 0)).forget()
    const third = await open(true)
    await third.keep("device", bytes("third device"))
    await third.name("Hill")
    await third.choose(1)
    assert.deepEqual((await open()).others(), [{id:0, name:"Hill"}])
})

test("a new unlock can return to a known computer without opening the damaged one", async () => {
    const {open, records} = await home()
    await (await open()).name("Harbour")
    const second = await open(true)
    await second.keep("device", bytes("other device"))
    const damaged = {iv:new Uint8Array(12), data:new ArrayBuffer(0)}
    records.set("host/1/device", damaged)
    const before = structuredClone(records)
    await assert.rejects(open())
    for (const id of [1, -1, 0.5, 2, null, "0"]) await assert.rejects(open(false, undefined, id))
    await assert.rejects(open(true, undefined, 0))
    await assert.rejects(open(false, async () => { throw Error("stopped") }, 0))
    assert.deepEqual(records, before)
    const first = await open(false, undefined, 0)
    assert.deepEqual(first.saved.device, bytes("first device"))
    assert.deepEqual((await open()).saved.parts.get("draft"), bytes("first words"))
    assert.deepEqual(records.get("host/1/device"), damaged)
})

test("leaving the first room keeps every other computer and its original sealed records", async () => {
    const {records, open} = await home()
    await (await open()).name("Harbour")
    const other = await open(true)
    await other.keep("device", bytes("second device"))
    await other.keep("desk/draft", bytes("keep these words"))
    await other.name("Hill")
    await other.choose(0)
    const room = await open()
    await room.keep("desk/pending", bytes("later"))
    const kept = [...records].filter(([name]) => name.startsWith("host/1/") || name === "credential")
    await room.forget()
    assert.deepEqual([...records.keys()].sort(), ["computers", "credential", "host/1/desk/draft", "host/1/device"])
    for (const [key, value] of kept) assert.equal(records.get(key), value)
    await assert.rejects(open(false, undefined, 0))
    const here = await open()
    assert.deepEqual(here.saved.device, bytes("second device"))
    assert.deepEqual(here.saved.parts.get("draft"), bytes("keep these words"))
    assert.deepEqual(here.others(), [])
    await assert.rejects(here.choose(0))
    const next = await open(true)
    assert.equal(next.saved.device, undefined)
    assert.equal(next.saved.parts.size, 0)
    await next.keep("device", bytes("new device"))
    assert.deepEqual(next.others(), [{id:1, name:"Hill"}])
    assert.deepEqual((await open()).saved.device, bytes("new device"))
    await next.forget()
    assert.deepEqual((await open()).saved.device, bytes("second device"))
})

test("leaving the only room keeps the unlock and no room data, even after a last edit", async () => {
    const {records, open} = await home()
    const identity = records.get("credential")
    const room = await open()
    const save = room.keep("desk/pending", bytes("one more word"))
    const left = room.forget()
    await Promise.all([save, left])
    await assert.rejects(room.keep("desk/pending", bytes("too late")))
    await assert.rejects(room.name("Gone"))
    await assert.rejects(room.forget())
    assert.equal(records.get("credential"), identity)
    assert.deepEqual([...records.keys()].sort(), ["computers", "credential"])
    await assert.rejects(open())
    const fresh = await open(true)
    assert.deepEqual(fresh.others(), [])
    assert.equal(fresh.saved.device, undefined)
    await fresh.keep("device", bytes("next"))
    assert.deepEqual((await open()).saved.device, bytes("next"))
})

test("an interrupted departure keeps the whole visit, including any later drafts", async () => {
    const {records, open} = await home()
    const room = await open(true)
    await room.keep("device", bytes("room device"))
    await room.keep("desk/draft", bytes("waves"))
    const old = structuredClone(records)
    let writes = 0
    const active = await open(false, async changes => {
        writes++
        assert.deepEqual(changes.map(([name]) => name).sort(), ["computers","host/1/desk/draft","host/1/device"])
        assert.equal(changes.filter(([, value]) => value === undefined).length, 2)
        throw Error("interrupted")
    })
    await assert.rejects(active.forget(), /interrupted/)
    assert.equal(writes, 1)
    assert.deepEqual(records, old)
    assert.deepEqual((await open()).saved.parts.get("draft"), bytes("waves"))
    await (await open()).forget()
    assert.deepEqual((await open()).saved.parts.get("draft"), bytes("first words"))
    assert.equal([...records.keys()].some(name => name.startsWith("host/")), false)
})
