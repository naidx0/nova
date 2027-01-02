import {gone, lasts, says} from "./ago.mjs"
import {ICONS, MAKERS, mark} from "./dots.mjs"
import {atwork, later} from "./signs.mjs"

export const el = id => document.getElementById(id)
export function node(tag, cls = "", text = "") {
    const item = document.createElement(tag)
    if (cls) item.className = cls
    item.textContent = text
    return item
}
export function button(label, tap, cls = "") {
    const item = node("button", cls, label)
    item.onclick = tap
    return item
}
/** The sign of one that helps, the same as in the window: the icon of whoever makes its agent in the colour of that one, and at its
    foot a small sign that says how it stands. */
const STANDS = {asks:"asks", fresh:"done", seen:"done seen", stopped:"wrong", halted:"stopped", limit:"limit", waits:"waits", asleep:"asleep"}
export function who(agent, state) {
    const item = node("i", "who"), known = Object.hasOwn(MAKERS, agent)
    item.ariaHidden = "true"
    if (known) item.dataset.agent = agent
    // Only the drawings shipped with Nova, as below.
    item.innerHTML = known ? MAKERS[agent] : MAKERS[""]
    if (state === "working") item.append(logo(8, "ring"))
    else if (Object.hasOwn(STANDS, state)) item.append(node("i", "foot " + STANDS[state]))
    return item
}
export function icon(name, cls = name) {
    const item = node("i", cls)
    item.ariaHidden = "true"
    // Only the drawings shipped with Nova. Every word from a computer goes through textContent.
    item.innerHTML = ICONS[name]
    return item
}
for (const slot of document.querySelectorAll("[data-icon]")) slot.replaceWith(icon(slot.dataset.icon))

export const reduce = matchMedia("(prefers-reduced-motion: reduce)")
const visible = new Set()
const clocks = new Set()
let frame, timer
export function clock(item, now) {
    if (item.dataset.gone != null) {
        item.ariaLabel = gone(item.dataset.gone, now - item.dataset.then, item.dataset.means, item.dataset.silent != null)
        return
    }
    if (item.dataset.then != null) {
        const text = says[item.dataset.says](now - item.dataset.then)
        if (item.textContent !== text) item.textContent = text
        return
    }
    const s = Math.max(0, Math.floor((now - Number(item.dataset.since)) / 1000))
    // In the words of the window: all of them in a talk, the first at the end of a line.
    const short = item.dataset.short != null
    const minutes = Math.floor(s / 60), hours = Math.floor(s / 3600)
    const text = s < 60 ? s + " s" : s < 600 && !short && s % 60 ? minutes + " min " + s % 60 + " s" : s < 3600 ? minutes + " min"
        : short ? hours + " h" : hours + " h " + minutes % 60 + " min"
    if (item.textContent !== text) {
        item.ariaLabel = "Working " + text
        item.textContent = text
    }
}
export const WAITS = "Messages will be sent when it's back online"
/** Which computer is away. A guest has no sign of it: that one is somebody else's. */
export const absent = view => view.owner && view.reach === "Away" && view.which && {...view.which, silent:view.silent}
/** The computer that is away, as in the window: its own sign, dimmed, with one small mark, and its short name. */
export function asleep({nick, made, seen, silent}, means = WAITS) {
    // The mark says that it sleeps, and of one that only does not answer nobody knows that.
    const item = node("span", "gone"), is = node("i", `computer-is ${made}`), mark = node("i", silent ? "gone-is silent" : "gone-is")
    mark.append(is)
    item.append(mark, node("span", "clip", nick))
    item.role = "img"
    // It says since when, also when it has stood there for long.
    Object.assign(item.dataset, {gone:nick, means, then:seen || Date.now(), ...silent && {silent:""}})
    clock(item, Date.now())
    watcher.observe(item)
    return item
}
/** How long ago something was. It says it by itself from then on. */
export function ago(then, how = "brief") {
    const item = node("time")
    item.dataset.then = then
    item.dataset.says = how
    clock(item, Date.now())
    watcher.observe(item)
    return item
}
function times() {
    clearTimeout(timer)
    if (document.hidden || !clocks.size) return
    const now = Date.now()
    let next = Infinity
    for (const item of clocks) {
        clock(item, now)
        next = Math.min(next, item.dataset.then == null ? 1000 : lasts(now - item.dataset.then))
    }
    // No longer than a timer can be.
    timer = setTimeout(times, Math.min(next, 86_400_000))
}
function drawMark(canvas, time = performance.now()) {
    const size = Number(canvas.dataset.size)
    const ink = [245,245,245]
    if (canvas.dataset.busy) atwork(canvas, time / 1000, canvas.dataset.busy, size, ink, reduce.matches)
    else mark(canvas, 0, {size, busy:false, ink})
}
function tick(time) {
    frame = undefined
    if (document.hidden || !visible.size) return
    // What is away is seen, too, and is no canvas.
    for (const canvas of visible) if (canvas.dataset.busy) drawMark(canvas, time)
    frame = later(tick, reduce.matches)
}
export const watcher = new IntersectionObserver(entries => {
    for (const e of entries) {
        const group = e.target.tagName === "TIME" ? clocks : visible
        if (e.isIntersecting && e.target.isConnected) group.add(e.target)
        else group.delete(e.target)
        if (group === clocks) e.target.classList.toggle("live", clocks.has(e.target) && !document.hidden)
    }
    times()
    if (!frame) tick(performance.now())
})
function refresh() {
    for (const item of clocks) item.classList.toggle("live", !document.hidden)
    times()
    for (const canvas of document.querySelectorAll("canvas")) drawMark(canvas)
    if (!frame) tick(performance.now())
}
reduce.onchange = refresh
document.addEventListener("visibilitychange", refresh)
refresh()

export function logo(size, busy) {
    const canvas = node("canvas")
    canvas.dataset.size = size
    if (busy) {
        canvas.dataset.busy = busy
        // Words beside it say what it means.
        canvas.ariaHidden = "true"
        if (busy !== "waits") watcher.observe(canvas)
    } else canvas.ariaHidden = "true"
    drawMark(canvas)
    return canvas
}

/** How something stands, in the sign of the window. Solid: it is the person's turn. Open: it is not. None: nothing is to be done. */
const SIGNS = {asks:"asks", fresh:"done", stopped:"error", limit:"pause"}
export const sign = state => SIGNS[state] ? node("i", "cell " + SIGNS[state]) : state === "working" ? logo(14, "ring") : state === "waits" ? logo(14, "waits") : ""

export function replace(root, ...children) {
    for (const item of root.querySelectorAll("canvas[data-busy],time[data-since],time[data-then]")) {
        watcher.unobserve(item)
        visible.delete(item)
        clocks.delete(item)
    }
    root.replaceChildren(...children)
}

/** The one sheet that comes up from the foot. One pulls it down again, or presses beside it. */
const floor = el("sheet"), body = floor.firstChild.firstChild
export function sheet(name, ...items) {
    after = null
    body.replaceChildren(...name ? [node("h2", "clip", name)] : [], ...items)
    if (!floor.open) {
        floor.showModal()
        body.scrollTop = 0
    }
    floor.scrollTop = floor.scrollHeight
    return body
}
export function lower() {
    if (floor.open) floor.close()
}
/** What is to be done when the sheet that stands now is gone. */
let after
export const lowered = tell => { after = tell }
floor.onscroll = () => { if (floor.scrollTop < 8) lower() }
floor.onclick = event => { if (event.target === floor) lower() }
floor.onclose = () => {
    if (floor.open) return
    after?.()
    setTimeout(() => floor.open || body.replaceChildren(), 400)
}

/** A row that one pushes to the left for what can be done with it. One that stood open goes shut. */
let slid
export function shut() {
    slid?.scrollTo({left:0, behavior:reduce.matches ? "instant" : "smooth"})
    slid = null
}
export function slides(content, ...acts) {
    const row = node("div", "slides"), can = node("div", "can")
    can.append(...acts)
    row.append(content, can)
    row.onscroll = () => {
        if (row.scrollLeft < 8 || slid === row) return
        shut()
        slid = row
    }
    // A press on what was pushed aside only brings it back.
    row.addEventListener("click", event => {
        if (row.scrollLeft < 8 || !content.contains(event.target)) return
        event.stopPropagation()
        shut()
    }, true)
    return row
}

/** Keeps what stands there by its key, and makes only what says something else now. A row: its key, what it says, how it is made. */
export function keep(list, rows) {
    let active = document.activeElement
    const before = new Map([...list.children].filter(item => item.key).map(item => [item.key, item]))
    let here = list.firstChild
    for (const [key, value, make] of rows) {
        const old = before.get(key)
        // The same thing says the same. Another one with the same words, too.
        const stamp = old && old.value === value ? old.stamp : JSON.stringify(value)
        let item = old
        if (old?.stamp !== stamp) {
            item = make(old)
            item.key = key
            item.stamp = stamp
            if (item !== old && old?.contains(active)) active = item.matches("button") ? item : item.querySelector("button")
        }
        item.value = value
        if (item === old) before.delete(key)
        // What goes away by itself, and what says that something was put away, has no key and stays between them.
        while (here && !here.key) here = here.nextSibling
        if (item === here) here = here.nextSibling
        else list.insertBefore(item, here)
        if (!old || item === old) continue
        // What a finger pushed aside stays there when its words change.
        item.scrollLeft = old.scrollLeft
        if (here === old) here = here.nextSibling
        replace(old)
        old.remove()
        before.delete(key)
    }
    for (const item of before.values()) {
        item.key = null
        close(item)
    }
    if (list.contains(active) && document.activeElement !== active) active.focus({preventScroll:true})
}
/** Its place closes, and what stood below moves up. */
export function close(item) {
    const gone = () => { replace(item); item.remove() }
    if (reduce.matches || !item.offsetHeight) return gone()
    item.inert = true
    item.animate({height:[item.offsetHeight + "px", "0px"], opacity:[1, 0], overflow:["clip", "clip"]}, {duration:200, easing:"cubic-bezier(.23,1,.32,1)"}).onfinish = gone
}
