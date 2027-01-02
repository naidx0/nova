import {Again, cut, happened, isCut, stands} from "./again.mjs"
import {unlock} from "./vault.mjs"
import {database, read} from "./storage.mjs"
import {devices, paired} from "./computers.mjs"
import {inherited, remember} from "./home.mjs"
import {Input, Sentence, invitation, replies, ways} from "./input.mjs"
import {draw} from "./draw.mjs"
import {button, lower, node, sheet} from "./kit.mjs"
import {computers} from "./list.mjs"
import {came, closeCopy, fit, loader, placed, sends} from "./talk.mjs"
import {people, closeRoom} from "./room.mjs"

const el = id => document.getElementById(id)
if (location.hash) {
    el("link").value = invitation(location.hash)
    history.replaceState(null, "", location.pathname)
}
const main = document.querySelector("main")
const draft = el("draft")
const sentence = el("sentence")
const send = el("send")
const connect = el("connect")
const input = new Input(command => worker.postMessage(command))
loader(small => worker.postMessage({small}))
placed(place => worker.postMessage({place}))
const keeps = keep => new Sentence(text => worker.postMessage({keep, text}))
const kept = {sentence:keeps("sentence"), replies:keeps("replies")}, routine = kept.sentence
replies.keep = text => kept.replies.edit(text)
let worker, current, db, page
let failed = false
let changing = false
let adding = false
let elsewhere = false
let leaving
let nextScan
let online = navigator.onLine
const offline = "This phone is offline."
let relay, waiting
const again = new Again()
let home, saves = false
function reason() {
    if (!online) return offline
    if (relay === undefined) return ""
    return relay ? "" : "This phone can’t reach the relay."
}
let wake = 0, heard = 0, sent = 0, reading = false
const leavingRoom = () => current?.leaving || input.waiting?.action === "leave" || input.next?.action === "leave"

// An old frame can already be in the browser's queue when the phone wakes.
const reach = () => stands(online, heard === wake, current?.reach)

function resume() {
    if (!worker || failed) return
    if (!document.hidden && online) wake++
    if (current) display(page)
    else if (waiting === null) tells()
}
/** Before anything opened: what holds it up, and that it goes on by itself. */
function tells() {
    el("hint").textContent = online && relay ? "" : happened(online, relay)
}
/** The page is looked at again, or the line is another one. */
function looks() {
    if (online && !document.hidden && again.now()) return
    resume()
}
document.addEventListener("visibilitychange", looks)
navigator.connection?.addEventListener("change", looks)
// Whoever presses anything while the computer is away wants it there.
addEventListener("click", () => { if (relay === false || reach() !== "Here") resume() }, true)
addEventListener("online", () => {
    online = true
    looks()
})
addEventListener("offline", () => {
    online = false
    if (again.waiting) holds()
    else resume()
})

function stop(words) {
    failed = true
    closeCopy()
    closeRoom()
    worker?.terminate()
    main.inert = false
    if (leaving?.release) tabs.postMessage("unsaved")
    el("error").textContent = words
    el("reach").textContent = el("reach").dataset.state = "Away"
    draft.readOnly = true
    sentence.readOnly = true
    main.querySelectorAll("button").forEach(button => button.disabled = true)
}

let box, asked, own
/** The question that own words answer now. What was begun before it came is a message, as in the window, and so is all that
    one writes while it is put aside. */
function answers() {
    const ask = current?.rows.find(row => row.choices?.length && !row.aside)?.ask, empty = !draft.value.trim()
    own = empty || ask === asked && own
    asked = ask
    return own ? ask : undefined
}
let way = ways()
function controls() {
    const answer = answers()
    const busy = failed || changing || adding || !!leaving || input.locked || !!current?.leaving
    const state = [input.thread, input.saved, input.answering, draft.value, sentence.value, routine.saved, current?.running, current?.ends,
                   current?.room, current?.owner, page, reach(), busy, answer]
    if (box && state.every((value, index) => value === box[index])) return
    box = state
    const words = draft.value.trim().length > 0
    const read = !current?.owner && !["write", "ask"].includes(current?.room)
    const ask = current?.owner || current?.room === "ask" && reach() === "Here"
    const stop = ask && (current?.running || current?.ends) && !words
    draft.disabled = !input.thread
    draft.readOnly = busy || read
    draft.hidden = read && !draft.value && reach() !== "Here"
    draft.dataset.saved = input.saved ? "yes" : "no"
    if (page === "rows") fit()
    send.ariaLabel = stop ? "Stop" : "Send"
    send.hidden = read
    send.disabled = busy || read || !input.thread || !(stop || words) || (stop && reach() !== "Here")
    way = ways(ask && (current?.running || input.answering) && words, answer)
    el("later").hidden = !way.later
    el("later").disabled = busy
    el("new").disabled = busy
    sentence.readOnly = busy
    sentence.dataset.saved = routine.saved ? "yes" : "no"
    el("add").disabled = busy || !current?.owner || reach() !== "Here" || !sentence.value.trim()
    el("saving").textContent = !input.saved ? "Saving" :
        read && words ? reach() === "Here" ? "You can read here" : "Draft on this device" : ""
}

function press(action, extra) {
    if (!failed && !changing && !adding && !leaving && !leavingRoom() && input.press(action, extra)) {
        if (action === "leave") main.inert = true
        if (action === "send") sends()
        el("note").textContent = action === "leave" ? "Leaving room" : ""
        controls()
        return true
    }
}

/** How long a line may take before the page says what is in its way. */
const SLOW = 4000
/** Since when it connects: a clock, and nothing left of it once it took too long. */
let connects
function slow(state) {
    if (state !== "Connecting") {
        clearTimeout(connects)
        connects = undefined
    } else if (connects === undefined) connects = setTimeout(() => {
        connects = null
        display(page)
    }, SLOW)
    return connects === null
}

function display(target, copy) {
    if (failed) return
    page = target
    const visible = page === "rows" && !document.hidden && online
    if (visible !== reading || sent !== wake) {
        worker.postMessage({attention:{reading:visible, wake}})
        reading = visible
        sent = wake
    }
    const state = reach(), trouble = slow(state) || isCut(state) ? reason() : ""
    draw({...current, reach:state, trouble}, page, open, press, choose, copy)
    people(page === "rows" ? {...current, trouble} : null, state, press)
    controls()
}

function choose(computer) {
    // The page begins anew for it, and before the passkey its name is in no list that can be read.
    history.replaceState({...history.state, opens:current.others.find(it => it.id === computer)?.name}, "")
    moveAfterSaving({computer})
}

function moveAfterSaving(to) {
    if (changing || leaving || leavingRoom() || failed) return
    closeCopy()
    closeRoom()
    leaving = to
    main.inert = true
    connect.disabled = true
    if (!to.release && (!input.saved || !routine.saved)) el("note").textContent = "Saving changes"
    if (current) controls()
    whenSaved()
}

function open(thread) {
    if (thread === input.thread) go("rows")
    else return press("open", {thread})
}

// The list lies under everything else, so the system's own way back leads there, from the edge or by its button.
function go(target) {
    const at = history.state, thread = target === "rows" ? current.current : undefined
    if (target === "list") history.replaceState({page:target}, "")
    else if (at?.page !== target || at.thread !== thread) history.pushState({page:target, thread}, "")
    display(target)
}
addEventListener("popstate", ({state}) => {
    if (!current || !state) return
    if (state.page !== "rows" || state.thread === input.thread) display(state.page)
    else if (!current.threads.some(it => it.id === state.thread) || !open(state.thread)) display("list")
})

// A second QR can open in this very document. Clear the address at once and let the last edit finish.
addEventListener("hashchange", () => {
    const hash = location.hash
    history.replaceState(null, "", location.pathname)
    if (invitation(hash)) {
        nextScan = hash
        whenSaved()
    }
})

async function whenSaved() {
    if (elsewhere || failed || changing || leavingRoom() || !input.saved || !routine.saved || !kept.replies.saved) return
    if (leaving?.computer !== undefined) {
        changing = true
        return worker.postMessage(leaving)
    }
    if (leaving?.release) {
        // The other page can close or time out before the last save commits.
        const request = leaving
        const queue = await navigator.locks.query().catch(() => null)
        if (request !== leaving || failed) return
        if (queue?.pending.some(lock => lock.name === "nova-road")) return request.release(true)
        leaving = undefined
        main.inert = false
        if (current) controls()
        else connect.disabled = false
    }
    if (!nextScan) return
    if (!current) {
        if (!connect.disabled) {
            again.end()
            el("error").textContent = ""
            el("link").value = invitation(nextScan)
            el("digits").value = ""
            nextScan = null
            invite(true)
            el("retry").textContent = "Open saved work"
        }
        return
    }
    // Both addresses open the same cached file. Use the other one to start a fresh document.
    changing = true
    controls()
    location.replace((location.pathname.endsWith("/") ? "./index.html" : "./") + nextScan)
}

// A guest has no Inbox. Keep the words available to copy without putting them in another box.
function unsent(text) {
    const show = button("View unsent draft", () => sheet("Unsent draft", node("pre", "copy", text),
        button("Done", () => { lower(); show.remove() })), "more")
    el("notice").after(show)
}

/** The view with what is another one than the last time. Of a long list only that stretch comes. A worker from before an
    update sends all sessions. */
function hears(view, changes) {
    for (const list of ["rows", "threads"]) {
        const {from, gone, fresh} = changes[list] ?? {}
        if (!fresh) continue
        const old = view?.[list] ?? []
        changes[list] = old.slice(0, from).concat(fresh, old.slice(from + gone))
    }
    return {...view, ...changes}
}

let received, through = 0
function live({view:changes, goes, note, ack, awake, words, copy, small}) {
    if (ack < through) return
    through = ack
    const view = received = hears(received, changes)
    // The change of session can arrive one redraw before the acknowledgement. Keep its deltas,
    // but never show the previous draft under the new heading.
    if (ack < input.serial && view.current !== input.thread) return
    heard = awake
    if (main.hidden) {
        clearTimeout(waiting)
        again.end()
        sentence.value = words.sentence ?? ""
        replies.all = JSON.parse(words.replies ?? "{}")
        document.body.append(el("error"))
        el("rows").append(el("writer"))
        el("pair").hidden = true
        main.hidden = false
    }
    const sent = input.waiting
    const departing = leavingRoom()
    const text = input.show(view, ack, lost => {
        if (view.owner) input.sendOne({action:"recover", ...lost})
        else unsent(lost.text)
    })
    if (sent?.action === "recover" && ack === sent.serial) {
        if (note) unsent(sent.text)
        else note = "Your draft from the previous session is in the Inbox."
    }
    if (sent?.action === "routine" && ack === sent.serial && !note && sentence.value === sent.text) {
        sentence.value = ""
        routine.edit("")
    }
    if (sent?.action === "reply" && ack === sent.serial && !note) replies.sent(sent.text)
    if (draft.value !== text) draft.value = text
    if (note) el("note").textContent = note
    const enter = page !== "list" || sent?.action === "open" || sent?.action === "new"
    const moves = !page || enter && view.current !== current?.current
    current = {...view, note}
    if (departing || view.leaving) {
        main.inert = !!leavingRoom()
        el("note").textContent = leavingRoom() ? "Leaving room" : note || ""
    }
    if (sent?.action === "read" && ack === sent.serial && note && !copy) copy = {request:sent.request, text:null}
    if (moves) {
        // After a new start the way back is still there.
        if (!page && history.state?.page !== "rows") history.replaceState({page:"list"}, "")
        go(view.current ? "rows" : "list")
    } else if (goes) go("rows")
    if (!(moves || goes) || copy) display(page, copy)
    came(small)
    whenSaved()
}

sentence.oninput = () => {
    routine.edit(sentence.value)
    controls()
}
el("create").onsubmit = event => {
    event.preventDefault()
    if (el("add").disabled) return
    if (routine.saved) press("routine", {text:sentence.value})
    else {
        adding = true
        controls()
    }
}

draft.oninput = () => {
    input.edit(draft.value)
    controls()
}
draft.onkeydown = event => {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing && draft.value.trim()) {
        event.preventDefault()
        send.click()
    }
}
// A press beside the words does not take the keyboard away, and so nothing moves under the finger.
el("box").onmousedown = event => { if (event.target !== draft) event.preventDefault() }
el("back").onclick = () => history.back()
el("centre").onclick = () => go("control")
el("new").onclick = () => press("new")
el("later").onclick = () => press(way.later)
send.onclick = () => press(...send.ariaLabel === "Stop" ? ["stop"] : way.send === "send" ? ["send", {ask:answers()}] : [way.send])

// On a phone the keyboard can take away only from what is seen, and the system can push that up as well.
function keyboard() {
    const area = window.visualViewport
    const root = document.documentElement.style
    const typing = area && area.scale === 1 && area.height < innerHeight
    root.setProperty("--available", typing ? area.height + "px" : "100dvh")
    root.setProperty("--above", typing ? area.offsetTop + "px" : "0px")
    document.documentElement.classList.toggle("typing", !!typing)
    if (page === "rows") fit()
    if (document.activeElement === sentence) el("create").scrollIntoView({block:"nearest"})
}
window.visualViewport?.addEventListener("resize", keyboard)
window.visualViewport?.addEventListener("scroll", keyboard)
keyboard()

function invite(show) {
    el("others").replaceChildren()
    el("invite").hidden = !show
    const scanned = show && !!el("link").value
    el("link").hidden = document.querySelector('label[for="link"]').hidden = scanned
    el("digits").required = el("link").required = show
    connect.textContent = show ? "Connect" : "Unlock"
    el("hint").textContent = scanned
        ? "Enter the six digits on your computer. Your passkey will protect this device."
        : show
        ? "Use the link and six digits on your other computer. This device will ask you to unlock a passkey."
        : "Use your passkey to open " + (history.state?.opens ?? "the work saved on this device") + "."
}

async function ready(retry = false) {
    const records = await read(db)
    home = !records.size && await inherited(registration)
    const saved = saves = paired(records) || !!home
    const scanned = !!el("link").value
    invite(!saved || scanned)
    el("retry").hidden = !saved
    el("retry").textContent = scanned ? "Open saved work" : retry ? "Use a new invitation" : "Add a computer"
    connect.disabled = false
    whenSaved()
}

/** The line was cut: the same goes on by itself, with the key and the digits that it has. */
function holds() {
    tells()
    again.waits(() => start(undefined, again.request), online)
}

async function cannotOpen(others, isCut) {
    clearTimeout(waiting)
    worker?.terminate()
    worker = undefined
    if (current) return stop("Nova stopped saving. Copy any unsaved words before reopening this tab.")
    try {
        // It may have got as far as a device of its own, which goes on without the invitation.
        const {request} = again
        if (request?.link && devices(await read(db)) > request.devices) request.link = request.digits = ""
        await ready(true)
        if (!isCut || el("link").value) again.end()
        if (el("link").value) return
        if (again.request) {
            relay &&= undefined
            invite(false)
            el("retry").hidden = false
            el("retry").textContent = "Use a new invitation"
            connect.textContent = "Try now"
            if (others) el("others").append(computers(others, start))
            return holds()
        }
        if (others?.length && el("invite").hidden) {
            el("error").textContent = "Nova couldn’t open this computer. Try again or choose another computer below."
            connect.textContent = "Try again"
            el("others").append(computers(others, start))
        } else el("error").textContent = "Nova could not connect. Check your passkey and the invitation, then try again."
    } catch {
        again.end()
        stop("Nova cannot read this device's saved work.")
    }
}

el("retry").onclick = () => {
    const add = el("invite").hidden
    again.end()
    el("error").textContent = ""
    el("link").value = el("digits").value = ""
    invite(add)
    el("retry").hidden = !saves
    el("retry").textContent = add ? "Open saved work" : "Add a computer"
    el(add ? "link" : "connect").focus()
}

el("pair").onsubmit = event => {
    event.preventDefault()
    if (elsewhere) openHere()
    else if (!again.now()) start()
}

/** `kept`: what a line that was cut goes on with. Else the person chose this, and is asked for the passkey. */
async function start(selected, kept) {
    if (connect.disabled) return
    if (!kept) again.end()
    const link = kept ? kept.link : el("link").value.trim()
    el("others").replaceChildren()
    relay = waiting = undefined
    const digits = kept ? kept.digits : el("digits").value
    el("link").value = el("digits").value = ""
    el("invite").hidden = true
    if (kept) tells()
    else el("hint").textContent = ""
    connect.disabled = el("retry").hidden = true
    connect.textContent = "Connecting"
    el("error").textContent = ""
    try {
        const saved = await read(db)
        const fromBrowser = !saved.size && !link && home
        const {profile, key} = kept || await unlock(fromBrowser ? home.profile : saved.get("credential"))
        const request = again.request = {profile, key, link, digits, selected:kept ? kept.selected : selected, devices:devices(saved)}
        if (link && !online) return cannotOpen(undefined, true)
        worker = new Worker("worker.mjs", {type:"module"})
        worker.onerror = event => {
            event.preventDefault()
            // A program that did not come says nothing of itself. One that broke does.
            cannotOpen(undefined, !event.message)
        }
        worker.onmessage = ({data}) => {
            if (data.kept) return stop("Nova could not clear this room. Reopen the phone page and try leaving again.")
            if (data.failed) return cannotOpen(data.others, data.cut)
            if (data.connected !== undefined) {
                relay = data.connected
                if (data.lost) resume()
                else if (current) {
                    if (reach() !== "Here") display(page)
                } else if (waiting === undefined) {
                    // Keep the live attempt and its proof while a slow connection catches up.
                    waiting = setTimeout(() => {
                        waiting = null
                        tells()
                    }, SLOW)
                } else if (waiting === null) tells()
                return
            }
            if (data.chosen) {
                remember()
                return location.reload()
            }
            try {
                if (data.saved) {
                    kept[data.saved].confirm()
                    if (adding && routine.saved) {
                        adding = false
                        if (current.owner && reach() === "Here") press("routine", {text:sentence.value})
                        else el("note").textContent = "Routine not added. Your draft is saved here."
                    }
                    controls()
                    return whenSaved()
                }
                if (data.pairing) remember(profile, data.pairing)
                if (home) {
                    remember()
                    home = undefined
                }
                live(data)
                worker.postMessage(null)
            } catch (error) {
                console.error(error)
                stop("Nova could not save this change. Copy your words before reopening this tab.")
            }
        }
        // `splices`: this page can take a part of the sessions. A worker sends all of them to one that does not say so.
        worker.postMessage({profile, key, link, digits, selected:request.selected, splices:true,
                            install:navigator.standalone === false, inherited:fromBrowser?.sealed})
    } catch {
        cannotOpen()
    }
}

// A camera can open a new tab. Ask the first one to save and release its lock. Never send a link or words.
const tabs = typeof BroadcastChannel === "function" && new BroadcastChannel("nova-road")
function waitHere(words) {
    elsewhere = true
    invite(false)
    el("hint").textContent = words || "Nova is open in another tab. Moving here will save your drafts and close the other view."
    connect.textContent = "Open here"
    connect.disabled = false
}

function openHere() {
    if (connect.disabled) return
    connect.disabled = true
    connect.textContent = "Waiting for the other tab"
    const request = new AbortController()
    const timer = setTimeout(() => request.abort("Open the other Nova tab and let it finish saving. Then try again here."), 10000)
    if (tabs) tabs.onmessage = ({data}) => {
        if (data === "unsaved") request.abort("Copy your unsaved words from the other tab. Then close it and open Nova here.")
    }
    navigator.locks.request("nova-road", {signal:request.signal}, lock => {
        clearTimeout(timer)
        if (tabs) tabs.onmessage = null
        return hold(lock)
    }).catch(() => {
        clearTimeout(timer)
        if (request.signal.aborted) waitHere(request.signal.reason)
        else stop("Nova cannot open this device's saved work.")
    })
    if (tabs) tabs.postMessage("open")
}

async function hold(lock) {
    if (!lock) return waitHere(tabs ? null : "Close the other Nova tab before continuing here.")
    elsewhere = false
    db = await database()
    await ready()
    const move = await new Promise(resolve => {
        addEventListener("pagehide", () => resolve(false), {once:true})
        if (tabs) tabs.onmessage = ({data}) => {
            if (data !== "open") return
            if (failed) return tabs.postMessage("unsaved")
            if (nextScan) return
            if (!current && (connect.disabled || el("link").value || el("digits").value)) return
            moveAfterSaving({release:resolve})
        }
    })
    if (tabs) tabs.close()
    worker?.terminate()
    db.close()
    if (move) location.reload()
}
addEventListener("pageshow", event => { if (event.persisted) location.reload() })
if (navigator.locks) {
    navigator.locks.request("nova-road", {ifAvailable:true}, hold).catch(() => stop("Nova cannot open this device's saved work."))
} else stop("Open Nova in a browser with secure storage.")

// Storage and a live session still work if this browser cannot save the site itself.
const registration = navigator.serviceWorker?.register("./sw.js", {updateViaCache:"none"}).catch(() => {
    if (!navigator.serviceWorker.controller) el("note").textContent = "Reopen Nova online to save an offline copy."
})
