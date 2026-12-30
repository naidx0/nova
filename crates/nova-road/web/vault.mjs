// The saved profile names a platform credential. The wrapping key lives only in this session.
const random = size => crypto.getRandomValues(new Uint8Array(size))
const unavailable = () => new Error("Nova could not open this device's key store.")

export async function unlock(profile, credentials = navigator.credentials) {
    let result
    if (profile === undefined) {
        const salt = random(32)
        const created = await credentials.create({publicKey: {
            rp: {name: "Nova"},
            user: {id: random(32), name: "Nova", displayName: "Nova"},
            challenge: random(32),
            pubKeyCredParams: [-7, -257].map(alg => ({type: "public-key", alg})),
            authenticatorSelection: {authenticatorAttachment: "platform", userVerification: "required"},
            extensions: {prf: {eval: {first: salt}}},
        }})
        const prf = created.getClientExtensionResults().prf
        if (!prf?.enabled) throw unavailable()
        profile = {version: 1, id: created.rawId, salt}
        result = prf.results?.first
    }
    if (profile?.version !== 1 || !(profile.id instanceof ArrayBuffer) || !profile.id.byteLength ||
        !(profile.salt instanceof Uint8Array) || profile.salt.length !== 32) throw unavailable()
    if (!result) {
        const credential = await credentials.get({publicKey: {
            challenge: random(32),
            userVerification: "required",
            allowCredentials: [{type: "public-key", id: profile.id, transports: ["internal"]}],
            extensions: {prf: {eval: {first: profile.salt}}},
        }})
        result = credential.getClientExtensionResults().prf?.results?.first
    }
    if (!(result instanceof ArrayBuffer) || result.byteLength !== 32) throw unavailable()
    const material = new Uint8Array(result)
    try {
        const key = await crypto.subtle.importKey("raw", material, "AES-GCM", false, ["encrypt", "decrypt"])
        return {profile, key}
    } finally {
        material.fill(0)
    }
}

function options(name, iv) {
    return {name: "AES-GCM", iv, additionalData: new TextEncoder().encode("nova.road.v1/" + name)}
}

export async function seal(key, name, bytes) {
    const iv = random(12)
    const data = await crypto.subtle.encrypt(options(name, iv), key, bytes)
    return {iv, data}
}

export async function open(key, name, {iv, data}) {
    return new Uint8Array(await crypto.subtle.decrypt(options(name, iv), key, data))
}
