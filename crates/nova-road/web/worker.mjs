// All network work and the password exchange stay off the drawing thread.
import init, {begin} from "./pkg/nova_road.js"
import {database, persist, read, write} from "./storage.mjs"
import {open, seal} from "./vault.mjs"
import {alternatives, computer} from "./computers.mjs"
import {cut} from "./again.mjs"

const relay = undefined
// This worker opens only relay sockets. A path can carry a whole turn before a home relay is chosen.
let sockets = 0
self.WebSocket = class extends WebSocket {
    constructor(...args) {
        super(...args)
        this.addEventListener("open", () => {
            sockets++
            postMessage({connected:true})
            this.addEventListener("close", () => {
                sockets--
                postMessage({connected:sockets > 0, lost:true})
            })
        })
    }
}

self.novaConnected = () => sockets > 0

/** Whether the relay is there, before one more line to it is begun. */
self.novaAnswers = relay => fetch(new URL("/ping", relay), {mode:"no-cors", cache:"no-store", signal:AbortSignal.timeout(1500)}).then(() => true, () => false)

/** What the page alone knows and keeps, by its name: a sentence for By itself, own words to a question. */
const texts = ["sentence", "replies"]
let tab, place, words = {}, pairing, reach, name, made
self.novaView = async json => {
    try {
        const picture = JSON.parse(json)
        reach = picture.view.reach ?? reach
        name = picture.view.computer ?? name
        made = picture.view.made ?? made
        if (reach === "Here") {
            await place.name(name, made)
            picture.pairing = pairing
            pairing = undefined
        }
        picture.view.others = place.others()
        if (picture.view.computer) picture.view.computer = place.called(picture.view.computer)
        picture.words = words
        words = undefined
        postMessage(picture)
    } catch {
        novaFailed()
    }
}
self.novaFailed = () => postMessage({failed:true})
self.novaLeft = async () => {
    try {
        await place.forget()
        postMessage({chosen:true})
    } catch {
        postMessage({kept:true})
    }
}

self.onmessage = async ({data}) => {
    let records
    try {
        if (tab) {
            if (data === null) return tab.drawn()
            if (data.attention) return tab.attention(data.attention.wake, data.attention.reading)
            if (data.small) return tab.small(JSON.stringify(data.small))
            if (data.place) return tab.place(data.place.thread, data.place.above, data.place.held, data.place.rests)
            if (texts.includes(data.keep)) {
                await place.keep("desk/phone-" + data.keep, data.text ? new TextEncoder().encode(data.text) : undefined)
                return postMessage({saved:data.keep})
            }
            if (data.computer !== undefined) {
                await place.choose(data.computer)
                return postMessage({chosen:true})
            }
            const {serial, ...action} = data
            if (!tab.press(serial, JSON.stringify(action))) novaFailed()
            return
        }
        const {profile, key, link, digits, selected} = data
        // It comes over the same line, and without it nothing was opened yet.
        await init().catch(error => { throw cut(error) ? "cut" : error })
        const db = await database()
        records = await read(db)
        const commit = changes => write(db, changes)
        if (!records.size && data.inherited && !link) {
            const device = await open(key, "home", data.inherited)
            await persist(commit, key, profile, "device", device)
            records = await read(db)
        }
        place = await computer(records, key, profile, !!link, commit, selected)
        const saved = place.saved
        for (const name of texts) {
            const bytes = saved.parts.get("phone-" + name)
            if (!bytes) continue
            words[name] = new TextDecoder("utf-8", {fatal:true}).decode(bytes)
            bytes.fill(0)
            saved.parts.delete("phone-" + name)
        }
        self.novaKeep = place.keep
        if (data.install) {
            if (saved.device) pairing = await seal(key, "home", saved.device)
            self.novaKeep = async (name, bytes) => {
                if (name === "device") pairing = await seal(key, "home", bytes)
                return place.keep(name, bytes)
            }
        }
        const own = navigator.userAgent.match(/\b(iPhone|iPad|Android)\b/)?.[1] ?? "Phone"
        postMessage({connected:false})
        tab = await begin(saved.device, saved.parts, link, digits, relay, own, data.splices)
    } catch (error) {
        if (!records) return postMessage({failed:true, cut:error === "cut"})
        const others = await alternatives(records, data.key, !!data.link, data.selected).catch(() => [])
        postMessage({failed:true, others, cut:error === "cut"})
    }
}
