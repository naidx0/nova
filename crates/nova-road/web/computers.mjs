// Keep the original computer at the original paths. Every later invitation starts a separate desk and identity.
import {open, seal} from "./vault.mjs"
import {restore, persist} from "./storage.mjs"

const list = "computers"
const failed = () => Error("Nova cannot open the saved computers.")

// After leaving the last room the unlock and an empty sealed list still belong to this phone.
export function paired(records) {
    if (!records.size) return false
    if (!records.has("credential") || !records.has(list) && !records.has("device")) throw failed()
    return records.has("device") || records.size > 2
}

/** How many devices of its own this phone has, one for each computer. */
export const devices = records => [...records.keys()].filter(name => name === "device" || /^host\/[1-9][0-9]*\/device$/.test(name)).length

async function readList(records, key) {
    if (!records.size) return {active:0, names:[], kinds:[]}
    const any = paired(records)
    if (!records.has(list)) return {active:0, names:[""], kinds:[]}
    const data = await open(key, list, records.get(list))
    const {active, names, kinds = []} = JSON.parse(new TextDecoder("utf-8", {fatal:true}).decode(data))
    if (!Array.isArray(names) || !Number.isSafeInteger(active) || !names.every(n => n === null || typeof n === "string") ||
        (any ? typeof names[active] !== "string" : names.length || active)) throw failed()
    return {active, names, kinds}
}

/** A number tells those of one name apart, the same one wherever it stands. */
function called(names, id) {
    const name = names[id]
    if (!name) return "Computer " + (id + 1)
    return names.indexOf(name) === names.lastIndexOf(name) ? name : name + " (" + (id + 1) + ")"
}

/** `made`: which sign it has, once it said so. An older list knows none. */
function others({names, kinds}, current) {
    return names.flatMap((name, id) => id === current || name === null ? []
        : [{id, name:called(names, id), ...typeof kinds[id] === "string" && {made:kinds[id]}}])
}

// A failed open may still have a readable, authenticated list. Never guess from file names.
export async function alternatives(records, key, add, selected) {
    if (!records.has(list)) return []
    const book = await readList(records, key)
    return others(book, add ? -1 : selected ?? book.active)
}

export async function computer(records, key, profile, add, commit, selected) {
    const book = await readList(records, key)
    const known = at => Number.isSafeInteger(at) && typeof book.names[at] === "string"
    if (!book.names.length && records.size && !add) throw failed()
    if (selected !== undefined && (add || !known(selected))) throw failed()
    // Files from another desk are never opened here. The full path also belongs to the seal.
    const groups = book.names.map(name => name === null ? null : new Map([["credential", records.get("credential")]]))
    for (const [name, value] of records) {
        if (name === list || name === "credential") continue
        if (typeof name !== "string") throw failed()
        const match = /^host\/([1-9][0-9]*)\/(.*)$/.exec(name)
        const group = groups[match ? Number(match[1]) : 0]
        const part = match ? match[2] : name
        if (!group || !(part === "device" || part.startsWith("desk/") && part.length > 5)) throw failed()
        group.set(part, value)
    }
    if (groups.some(group => group && !group.has("device"))) throw failed()
    // On an older installation there is no sealed list yet to confirm this unlock.
    if (add && groups.length && !records.has(list)) (await open(key, "device", records.get("device"))).fill(0)
    if (!groups.length || add) {
        const free = book.names.indexOf(null)
        book.active = free < 0 ? book.names.length : free
        book.names[book.active] = ""
        book.kinds[book.active] = null
    }
    const id = selected ?? book.active
    const folder = id ? "host/" + id + "/" : ""
    const saved = await restore(groups[id] || new Map(), key, folder)
    const index = async (value = book) => [list, await seal(key, list, new TextEncoder().encode(JSON.stringify(value)))]
    const pieces = new Set(groups[id]?.keys())
    pieces.delete("credential")
    const writing = new Set()
    let closed = false
    let last = Promise.resolve()
    const update = () => last = last.then(async () => commit([await index()]))
    if (id !== book.active) {
        book.active = id
        await update()
    }
    return {
        saved,
        async keep(name, bytes) {
            if (closed) {
                bytes?.fill(0)
                throw failed()
            }
            const saved = persist(async changes => {
                // The place and the device appear in one transaction, even if pairing stops halfway.
                if (name === "device") changes.push(await index())
                await commit(changes)
                if (bytes === undefined) pieces.delete(name)
                else pieces.add(name)
            }, key, profile, name, bytes, folder)
            writing.add(saved)
            try { await saved } finally { writing.delete(saved) }
        },
        async name(label, made) {
            if (closed) throw failed()
            if (!label || book.names[id] === label && (!made || book.kinds[id] === made)) return
            book.names[id] = label
            if (made) book.kinds[id] = made
            await update()
        },
        others: () => others(book, id),
        /** Its own name, which may not be kept yet. */
        called: (name = book.names[id]) => name === book.names[id] ? called(book.names, id) : name,
        async choose(at) {
            if (closed || !known(at) || at === id) throw failed()
            book.active = at
            await update()
        },
        async forget() {
            if (closed || book.active !== id) throw failed()
            closed = true
            await Promise.all([last, ...writing])
            // Keeping the other numbers leaves the other seals and their full paths intact.
            const names = book.names.slice()
            names[id] = null
            while (names.at(-1) === null) names.pop()
            const active = Math.max(0, names.findIndex(name => name !== null))
            const remove = [...pieces].map(piece => [folder + piece, undefined])
            await commit([...remove, await index({names, active, kinds:book.kinds.slice(0, names.length)})])
        },
    }
}
