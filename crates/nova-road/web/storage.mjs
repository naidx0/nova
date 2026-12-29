import {seal, open} from "./vault.mjs"

const failed = () => new Error("Nova could not open the saved work.")

export function database() {
    return new Promise((resolve, reject) => {
        const request = indexedDB.open("nova-road", 1)
        request.onupgradeneeded = () => request.result.createObjectStore("pieces")
        request.onerror = request.onblocked = () => reject(failed())
        request.onsuccess = () => {
            const db = request.result
            db.onversionchange = () => db.close()
            resolve(db)
        }
    })
}

export function read(db) {
    return new Promise((resolve, reject) => {
        const tx = db.transaction("pieces", "readonly")
        const store = tx.objectStore("pieces")
        const keys = store.getAllKeys()
        const values = store.getAll()
        tx.onabort = () => reject(failed())
        tx.oncomplete = () => resolve(new Map(keys.result.map((key, i) => [key, values.result[i]])))
    })
}

// An individual put can succeed and the transaction still fail.
export function write(db, changes) {
    return new Promise((resolve, reject) => {
        const tx = db.transaction("pieces", "readwrite", {durability: "strict"})
        tx.onabort = () => reject(failed())
        tx.oncomplete = () => resolve()
        const store = tx.objectStore("pieces")
        try {
            for (const [name, piece] of changes) {
                if (piece === undefined) store.delete(name)
                else store.put(piece, name)
            }
        } catch (error) {
            tx.abort()
            reject(error)
        }
    })
}

export async function restore(records, key, folder = "") {
    const parts = new Map()
    if (!records.size) return {parts}
    if (!records.has("credential") || !records.has("device")) throw failed()
    for (const [name, data] of records) {
        if (name === "credential" || name === "device") continue
        if (typeof name !== "string" || !name.startsWith("desk/") || name.length <= 5) throw failed()
        parts.set(name.slice(5), await open(key, folder + name, data))
    }
    const device = await open(key, folder + "device", records.get("device"))
    return {device, parts}
}

export async function persist(commit, key, profile, name, bytes, folder = "") {
    try {
        const changes = []
        if (name === "device") {
            if (!bytes?.length) throw failed()
            if (!folder) changes.push(["credential", profile])
        } else if (!name.startsWith("desk/") || name.length <= 5) throw failed()
        const where = folder + name
        changes.push([where, bytes === undefined ? undefined : await seal(key, where, bytes)])
        await commit(changes)
    } finally {
        bytes?.fill(0)
    }
}
