// WebKit copies cookies at installation, but each Home Screen app gets a fresh IndexedDB.
// Keep this one off every URL the site requests. Only the passkey can open the pairing.
const path = () => new URL("sw.js/home", location.href).pathname
const name = "__Secure-nova-home="
const encode = bytes => btoa(String.fromCharCode(...new Uint8Array(bytes)))
const decode = text => Uint8Array.from(atob(text), c => c.charCodeAt(0))

export function remember(profile, sealed) {
    if (navigator.standalone === undefined) return
    try {
        const value = sealed ? [profile.id, profile.salt, sealed.iv, sealed.data].map(encode).join(".") : ""
        document.cookie = name + value + "; Secure; SameSite=Strict; Path=" + path() + "; Max-Age=" + (value ? 31536000 : 0)
    } catch {
        // A browser that blocks cookies can still use its own saved work.
    }
}

export async function inherited(registration) {
    if (!navigator.standalone) return
    // Registration and the worker's reply share one deadline, even on the first launch offline.
    let timer, channel
    const deadline = new Promise(resolve => { timer = setTimeout(resolve, 2000) })
    try {
        const site = await Promise.race([registration, deadline])
        const worker = site?.active ?? site?.waiting ?? site?.installing
        if (!worker) return
        channel = new MessageChannel()
        const reply = new Promise(resolve => {
            channel.port1.onmessage = event => resolve(event.data)
            worker.postMessage("home", [channel.port2])
        })
        const entry = await Promise.race([reply, deadline])
        if (!entry) return
        const parts = entry.split(".")
        if (parts.length !== 4) return
        const [id, salt, iv, data] = parts.map(decode)
        if (!id.length || id.length > 1023 || salt.length !== 32 || iv.length !== 12 || data.length > 144 || data.length <= 16) return
        return {profile:{version:1, id:id.buffer, salt}, sealed:{iv, data:data.buffer}}
    } catch {
        return undefined
    } finally {
        clearTimeout(timer)
        channel?.port1.close()
    }
}
