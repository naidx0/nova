// No OS credentials. Every call gets a new in-memory authenticator and a private browser store.
import { test } from "node:test"
import assert from "node:assert/strict"
import { unlock, seal, open } from "../web/vault.mjs"

const bytes = n => crypto.getRandomValues(new Uint8Array(n))

function local({ missing = false } = {}) {
    const id = bytes(32)
    const secret = bytes(32)
    let salt
    let created = 0
    const api = {
        async create({ publicKey: request }) {
            assert.equal(request.authenticatorSelection.authenticatorAttachment, "platform")
            assert.equal(request.authenticatorSelection.userVerification, "required")
            assert.equal(request.challenge.byteLength, 32)
            salt = request.extensions.prf.eval.first.slice()
            created++
            return {
                rawId: id.slice().buffer,
                getClientExtensionResults: () => ({prf: {enabled: !missing}}),
            }
        },
        async get({ publicKey: request }) {
            assert.equal(request.userVerification, "required")
            assert.equal(request.allowCredentials.length, 1)
            assert.equal(request.challenge.byteLength, 32)
            assert.ok(Buffer.from(request.allowCredentials[0].id).equals(id))
            assert.ok(Buffer.from(request.extensions.prf.eval.first).equals(salt))
            return {
                rawId: id.slice().buffer,
                getClientExtensionResults: () => missing ? {} : {prf:{results:{first:secret.slice().buffer}}},
            }
        },
    }
    return { api, created: () => created }
}

test("reopening uses the same platform credential and needs no exportable key", async () => {
    const fake = local()
    const { profile, key } = await unlock(undefined, fake.api)
    assert.equal(key.extractable, false)
    assert.equal(key.algorithm.name, "AES-GCM")
    const body = new TextEncoder().encode("a pretend draft")
    const sealed = await seal(key, "draft", body)
    assert.ok(!Buffer.from(sealed.data).includes(Buffer.from(body)))
    const reopened = await unlock(structuredClone(profile), fake.api)
    assert.equal(fake.created(), 1)
    const restored = await open(reopened.key, "draft", structuredClone(sealed))
    assert.ok(Buffer.from(body).equals(Buffer.from(restored)))
    await assert.rejects(open(reopened.key, "device", sealed))
})

test("an unsupported store or an unreadable profile never becomes a fresh pairing", async () => {
    const unsupported = local({missing: true})
    await assert.rejects(unlock(undefined, unsupported.api))
    const fake = local()
    for (const profile of [null, {}, {version: 99}]) {
        await assert.rejects(unlock(profile, fake.api))
    }
    assert.equal(fake.created(), 0)
})

test("a platform supporting output at creation needs only one touch", async () => {
    const key = bytes(32)
    const { key: locked } = await unlock(undefined, {
        create: async () => ({
            rawId: bytes(24).buffer,
            getClientExtensionResults: () => ({prf: {enabled:true, results:{first:key.buffer}}}),
        }),
        get: async () => { throw Error("second touch") },
    })
    assert.equal(locked.extractable, false)
    assert.ok(key.every(b => b === 0))
})
