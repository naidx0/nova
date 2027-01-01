import {isCut, reachWord} from "./again.mjs"
import {away, inbox} from "./inbox.mjs"
import {WAITS, absent, ago, asleep, button, el, icon, lower, lowered, node, sheet} from "./kit.mjs"
import {leaves, sessions} from "./list.mjs"
import {plan} from "./plan.mjs"
import {copy, looks, talk} from "./talk.mjs"

// Other words that were typed for this thread on another device.
let apart
function also(it, thread, press) {
    const key = JSON.stringify([it, thread])
    if (apart === key) return
    apart = key
    const line = el("also")
    line.hidden = !it
    if (!it) return line.replaceChildren()
    line.ariaLabel = it.on
    line.replaceChildren(node("span", "", it.on), node("p", "clip", it.text),
        ...it.ways.map(([way, name]) => button(name, () => press("draft", {thread, draft:it.draft, rev:it.rev, with:way}))))
}

// What fits behind an @, over the box. A press puts it into the words, and the keyboard stays.
let fits
function names(view, press) {
    const key = JSON.stringify([view.names, view.draft, view.current])
    if (fits === key) return
    fits = key
    const list = el("names")
    list.hidden = !view.names
    list.onmousedown = event => event.preventDefault()
    list.replaceChildren(...(view.names || []).map(([sign, name, about, group, then], n) => {
        const row = button("", () => press("put", {thread:view.current, text:view.draft, n, name})), mark = node("i")
        mark.dataset.sign = sign
        mark.ariaHidden = "true"
        const tells = node("small", "clip", about)
        if (then != null) tells.append(", ", ago(then))
        row.append(mark, node("span", "clip", name), tells, node("small", "", group))
        return row
    }))
    list.scrollTop = 0
}

/** One of several, in the sheet. */
function choice(name, under, on, tap) {
    const item = button("", tap, "choice")
    item.ariaPressed = String(on)
    const small = node("small", "clip")
    small.append(under)
    item.append(node("span", "clip", name), small)
    if (on) item.append(icon("check"))
    return item
}

// Who answers. The list is the desk's own: what is used, what is a favourite, what is older.
let picks = false, listed
export function models(view, press) {
    const it = view.choosing
    // Nobody is there who could answer: the message waits until one is chosen.
    if (view.asksWho && !picks) picks = press("models", {thread:view.current})
    if (!picks || !it || listed === JSON.stringify([it, view.memory])) return
    listed = JSON.stringify([it, view.memory])
    const all = it.rows.map(row => row.head ? node("h2", "", row.head) :
        row.more ? button(row.more, () => press("older_models", {group:row.group}), "older") :
        choice(row.title, "", row.on, () => press("model", {n:row.n, name:row.name, last:!!row.last})))
    const efforts = node("div", "efforts")
    efforts.setAttribute("role", "group")
    efforts.ariaLabel = "How hard it thinks"
    efforts.append(...it.efforts.map((name, step) => {
        const item = button(name, () => press("effort", {step}))
        item.ariaPressed = String(step === it.effort)
        return item
    }))
    const [used, room] = view.memory || []
    // It comes and goes with a tap. Its place is kept, so that the rows stay under the finger.
    const mine = button(it.for_new || "\u00a0", () => press("for_new"), "older")
    mine.style.visibility = it.for_new ? "" : "hidden"
    sheet(it.asks || "Who answers", efforts, ...all, mine, node("small", "memory", room ? used.toLocaleString() + " of " + room.toLocaleString() + " tokens of its memory are used" : ""))
    lowered(() => { picks = false; listed = undefined })
}

// What is settled, set aside or failed looks as before, so it says so over its box. Only what is settled has the check mark.
let stays
function settled(it, thread, press) {
    const key = JSON.stringify([it || null, thread])
    if (stays === key) return
    stays = key
    el("away").hidden = !it
    el("away").replaceChildren(...it ? [it.back ? icon("check") : "", node("b", "", it.is), node("span", "clip", it.says),
        ...it.again ? [button(it.again, () => press("goes_on", {thread, helper:thread, without:false}))] : [],
        ...it.without ? [button(it.without, () => press("goes_on", {thread, helper:thread, without:true}))] : [],
        ...it.back ? [button("Bring back", () => press("settle", {thread:it.back, settled:false}))] : []] : [])
}

// The one that would answer cannot, and no other one is taken in silence.
let wants
function lacks(says, thread, press) {
    const key = JSON.stringify([says, thread])
    if (wants === key) return
    wants = key
    el("lacks").hidden = !says
    el("lacks").replaceChildren(...says ? [node("span", "", says),
        button("Choose another", () => { picks = press("models", {thread}) })] : [])
}

function box(view, thread, press) {
    const [name, effort] = view.model || [], full = view.memory && view.memory[0] / view.memory[1]
    el("model").hidden = !name
    el("model").replaceChildren(node("span", "clip", name), node("small", "", effort), node("small", full >= .85 ? "full" : "", full >= .85 ? "Memory " + Math.round(full * 100) + "%" : ""))
    el("model").onclick = () => {
        picks = press("models", {thread:view.current})
        el("draft").blur()
    }
    const it = view.places, where = el("places")
    where.hidden = !it
    if (!it) return
    const place = (what, sign, now, all) => {
        const item = button("", () => sheet(what, ...all()))
        item.ariaLabel = what + ": " + now
        item.append(icon(sign), node("span", "clip", now), icon("open", "arrow"))
        return item
    }
    const tell = (action, fields) => () => { if (press(action, {thread:view.current, ...fields})) lower() }
    where.replaceChildren(
        place("Project", "folder", it.project, () => it.projects.map(one => choice(one.name, [one.folder, one.computer].filter(Boolean).join(", "),
            one.name === it.project, tell("project", {project:one.id})))),
        ...it.computers.length > 1 ? [place("Computer", "computer", it.computer, () => it.computers.map(([n, name, words, seen]) =>
            choice(name, seen ? ago(seen, "seen") : words, name === it.computer, tell("computer", {n, name}))))] : [])
}

function header(view, screen, thread, own) {
    const list = screen === "list"
    el("back").hidden = list
    el("new").hidden = !view.owner || screen === "control"
    el("centre").hidden = !view.inbox || screen === "control"
    el("count").textContent = view.inbox?.count[0] || ""
    el("title").textContent = list ? view.computer === "web" ? "Nova" : view.computer : screen === "control" ? "Inbox" :
        thread?.new ? "New session" : thread?.name || "New session"
    el("where").textContent = screen === "rows" && thread?.project || ""
    el("reach").dataset.state = view.reach
    el("reach").textContent = reachWord(view.reach, view.silent)
    // What is in the way is said also while it still connects.
    const cut = isCut(view.reach) || !!view.trouble
    const gone = !view.saved && !view.trouble && absent(view)
    if (gone) el("notice").replaceChildren(asleep(gone, ""), WAITS + ".")
    else el("notice").textContent = view.saved
        ? "Saved messages. " + (view.trouble || "Waiting for your computer.")
        : !view.owner && cut ? view.status || view.trouble || "Waiting to reconnect to this room."
        : cut ? view.trouble ? view.trouble + " " + WAITS + "." : WAITS + "." : ""
    el("draft").placeholder = view.room === "read" && view.reach !== "Here" ? "" :
        view.room === "read" ? "You can read here" :
        view.room === "write" ? "Write to everybody here" :
        own ? own : view.room === "ask" ? "Write to everybody, or @agent" : thread?.new ? "Do anything" : "Say something"
    for (const id of ["list", "control", "rows"]) el(id).hidden = screen !== id
}

let prior, page, heading, last, boxed
export function draw(view, screen, open, press, choose, reply) {
    copy(view, reply)
    if (page !== screen || prior !== view.current) lower()
    if (screen !== "list") leaves()
    if (screen !== "control") away()
    const thread = view.threads.find(t => t.id === view.current)
    const own = view.rows.find(row => row.choices?.length)?.own
    const top = JSON.stringify([screen, own, view.computer, view.reach, view.which, view.trouble, view.saved, view.current,
                                view.inbox?.count[0], thread?.name, thread?.new, thread?.project, view.owner, view.room, view.status])
    if (heading !== top) header(view, screen, thread, own)
    heading = top
    if (screen === "rows") {
        const changed = prior !== view.current || page !== screen
        plan(view, press, open, changed)
        names(view, press)
        settled(view.away, view.current, press)
        lacks(view.lacks, view.current, press)
        also(view.rows.some(row => row.choices?.length) ? null : view.also, view.current, press)
        const now = JSON.stringify([view.current, view.model, view.memory, view.places])
        if (boxed !== now) box(view, thread, press)
        boxed = now
        talk(view, thread, press, open, changed)
        models(view, press)
        looks(view, press)
    } else if (screen === "list") {
        const key = JSON.stringify([view.computer, view.reach, view.which, view.threads, view.current, view.others, view.left, view.settled, view.owner, view.saved, view.note])
        if (page !== screen || last !== key) sessions(view, open, choose, press)
        last = key
    } else inbox(view, open, press)
    prior = view.current
    page = screen
}
