import {lies} from "./ago.mjs"
import {absent, ago, asleep, button, clock, el, icon, keep, logo, lower, lowered, node, replace, sheet, sign, watcher, who} from "./kit.mjs"

const history = el("history")
const follow = () => history.scrollHeight - history.clientHeight - history.scrollTop < 48
const down = el("down")
let bottom = true, put = 0, older, pressed
function end() {
    pressed = null
    history.scrollTop = history.scrollHeight
    put = history.scrollTop
    bottom = true
}
// New words can come before the browser says that somebody began to scroll up.
const ended = () => bottom &&= history.scrollTop >= put || follow()
history.addEventListener("scroll", () => {
    bottom = follow()
    down.hidden = history.scrollHeight - history.clientHeight - history.scrollTop < 400
    places()
    if (history.scrollTop < 600) older?.()
}, {passive:true})
down.onclick = end
/** Whoever opens something in the talk reads there and not at the end. It is held before the desk hears of the press. */
history.addEventListener("click", ({target}) => {
    const head = target.closest("[aria-expanded],summary,.said>.more"), row = head && [...history.children].find(item => item.contains(head))
    if (!row?.key || head.ariaExpanded && shownNow?.reach !== "Here") return
    const opens = head.ariaExpanded ? head.ariaExpanded === "false" : head.matches("summary") ? !head.parentElement.open : !!row.querySelector("p.long")
    pressed = {key:row.key, opens}
    if (opens) bottom = false
    places()
}, true)
/** A message goes to the end, and so does who sent it from beside a line that they had opened. */
export const sends = () => { if (pressed) end() }
for (const name of ["touchstart", "touchend", "touchcancel"]) history.addEventListener(name, event => {
    fingers = event.touches.length
    places()
}, {passive:true})
document.addEventListener("selectionchange", () => places())
/** The desk hears whether somebody reads further up: then it keeps that place when much was missed. It hears too whether a
 * finger or a choice of words is in the talk, for nothing folds under it, and when a turn is over since a second. */
let stands, tell, fingers = 0, over
export const placed = to => tell = to
const chosen = () => {
    const it = document.getSelection()
    return !!it && !it.isCollapsed && history.contains(it.anchorNode)
}
function places() {
    const thread = shownNow?.current, above = !bottom
    if (!thread) return
    const shown = shownNow.rows.length > 0, held = fingers > 0 || chosen(), [from, next] = shownNow.over ?? []
    if (over?.thread !== thread || over.from !== from) {
        clearTimeout(over?.timer)
        over = {thread, from, since:Date.now(), timer:from == null || next ? 0 : setTimeout(places, 1000)}
    }
    const rests = from == null || above || held || !next && Date.now() - over.since < 990 ? undefined : from
    if (stands?.thread === thread && stands.above === above && stands.held === held && stands.rests === rests && stands.shown === shown) return
    stands = {thread, above, held, rests, shown}
    tell?.(stands)
}
export function fit() {
    const draft = el("draft"), stay = ended(), at = draft.scrollTop
    draft.style.height = "auto"
    draft.style.height = draft.scrollHeight + "px"
    // Without its height for a moment it forgot where it was. Who speaks sees the last word.
    draft.scrollTop = draft.selectionEnd === draft.value.length ? draft.scrollHeight : at
    if (stay) end()
}
new ResizeObserver(() => { if (ended()) end() }).observe(history)

function time(since, short) {
    const item = node("time")
    item.dataset.since = since
    if (short) item.dataset.short = ""
    clock(item, Date.now())
    watcher.observe(item)
    return item
}
function lines(both) {
    if (!both) return []
    return both.map((n, at) => n ? node("span", at ? "less" : "added", (at ? "\u2212" : "+") + n) : "")
}

const kinds = {
    file:["files", "File, as it was when shared"],
    change:["changes", "Changes, as they were when shared"],
    page:["page", "Page link"],
    thread:["centre", "Session, up to when it was shared"],
    terminal:["terminal", "Open this terminal in the app"]
}
let shown, requested = 0
export function closeCopy() {
    if (shown) lower()
    shown = undefined
}
/** Asks for what is to be read, and opens the sheet for it at once. */
function look(action, name, about, press) {
    const args = {...about, request:++requested}
    if (!press(action, args)) return
    shown = {...args, name, words:node("pre", "copy", "Loading")}
    sheet(name, shown.words)
}
/** What came for the sheet that is open. */
export function copy(view, reply) {
    if (!shown) return
    if (!shown.words.isConnected || view.reach !== "Here" || shown.thread !== view.current ||
        shown.item && !view.rows.some(row => row.shared === shown.item && row.open)) closeCopy()
    else if (reply?.request !== shown.request) return
    else if (shown.item) shown.words.textContent = reply.text === null ? "This copy isn't available." : reply.text || "Empty"
    else {
        inside(shown.name, reply)
        shown = undefined
    }
}
function site(name, page) {
    const frame = node("iframe", "site")
    // Without its scripts, and without a way out of it.
    frame.sandbox = "allow-same-origin"
    frame.src = "page.html"
    frame.title = name
    frame.onload = () => {
        const made = new DOMParser().parseFromString(page, "text/html")
        for (const item of made.querySelectorAll("script,meta,base,link,iframe,frame,object,embed")) item.remove()
        for (const item of made.querySelectorAll("[href]:not([href^='#'],[href^='data:'])")) item.removeAttribute("href")
        frame.contentDocument.documentElement.replaceWith(frame.contentDocument.importNode(made.documentElement, true))
    }
    return frame
}
function seen(name, picture, drawing) {
    const image = node("img"), bytes = drawing ?? Uint8Array.from(atob(picture), c => c.charCodeAt(0))
    image.alt = name
    // A drawing begins with words, also after an empty line, and is one only when that is said.
    const words = drawing || bytes.find(it => ![0xef, 0xbb, 0xbf, 9, 10, 13, 32].includes(it)) === 60
    image.src = URL.createObjectURL(new Blob([bytes], {type:words ? "image/svg+xml" : ""}))
    return image
}
// A file stays open as it was read, whatever becomes of the computer meanwhile.
function inside(name, {text, html, picture, drawing, page, line, says}) {
    if (page != null) return sheet(name, site(name, page), node("small", "memory", says))
    if (picture || drawing) {
        const image = seen(name, picture, drawing)
        const gone = () => URL.revokeObjectURL(image.src)
        return image.decode().then(() => { sheet(name, image); lowered(gone) }, () => { gone(); inside(name, {says:"Can't show this image."}) })
    }
    const under = node("small", "memory", says)
    if (html) return sheet(name, answer({html}), under)
    const all = (text ?? "").split("\n"), at = node("span", "at", all[line - 1]), words = node("pre", "file")
    if (at.textContent) words.append(all.slice(0, line - 1).join("\n") + "\n", at, "\n" + all.slice(line).join("\n"))
    else words.textContent = text
    const body = sheet(name, ...text == null ? [] : [words], under)
    if (at.isConnected) body.scrollTop = at.getBoundingClientRect().top - body.getBoundingClientRect().top - 300
}
function shared(row, view, press) {
    const [is, what] = kinds[row.kind]
    const card = button("", () => look("read", row.name, {thread:view.current, item:row.shared}, press), "thing")
    card.disabled = !row.open || row.kind === "terminal" || view.reach !== "Here"
    card.append(icon(is), node("span", "clip", row.name), node("small", "", row.open ? what : "No longer shared"))
    return card
}

// A growing answer keeps its place, any selection and all that stands above its last thought.
function answer(row, old) {
    const item = old?.matches(".answer") ? old : node("article", "answer")
    for (const [n, html] of row.html.entries()) {
        const part = item.children[n] ?? item.appendChild(node("div"))
        if (part.html === html) continue
        part.html = html
        // Made by the engine out of what an agent wrote. All signs that came from there are written out as signs.
        part.innerHTML = html
        for (const link of part.querySelectorAll("a")) {
            link.target = "_blank"
            link.rel = "noreferrer"
        }
    }
    while (item.childElementCount > row.html.length) item.lastChild.remove()
    return item
}

/** Nova wrote it and not the person, mostly which step of a plan begins here: a quiet line, and that it was tried before. */
function ofNova(row, press, thread) {
    const item = node("article", "step of-nova"), words = node("span", "", row.text)
    item.append(words, ...row.step ? [node("small", "", row.step)] : [])
    if (row.note || row.again || row.now || row.back) item.append(under(row, press, thread))
    return item
}

function said(row, press, thread) {
    if (row.step !== undefined && row.step !== null) return ofNova(row, press, thread)
    const item = node("article", row.by === "you" ? "said you" : "said"), words = node("p", "", row.text)
    item.classList.toggle("waits", !!row.waits)
    if (row.from) item.append(node("bdi", "from", row.from))
    if (row.to) item.append(node("bdi", "from", row.to))
    const long = row.by === "you" && (row.text.length > 500 || row.text.split("\n").length > 9), more = button("", () => {
        opened.delete(row.id) || opened.add(row.id)
        fades()
    }, "more")
    const fades = () => {
        words.classList.toggle("long", !opened.has(row.id))
        more.textContent = opened.has(row.id) ? "Show less" : "Show more"
    }
    if (long) fades()
    item.append(words, ...long ? [more] : [], ...(row.files || []).map(name => node("small", "", name)))
    item.append(under(row, press, thread))
    return item
}

/** Whether a message has arrived, and what one can do while it has not. */
function under(row, press, thread) {
    const item = node("small", "under", [row.note, row.with && "with " + row.with].filter(Boolean).join(", "))
    const way = (name, action) => button(name, () => press(action, {thread, item:row.id.split("-").slice(0, -1).join("-")}))
    if (row.again) item.append(way("Send again", "again"))
    if (row.now) item.append(way("Send now", "now"))
    if (row.back) item.append(way(row.backs, "take_back"))
    return item
}

/** What a command prints, at its end: only this changes while one looks at it, so a finger on its Stop stays on it. */
function printed(out, text) {
    if (out.textContent === text) return
    const stay = !out.textContent || out.scrollHeight - out.clientHeight - out.scrollTop < 8
    out.textContent = text
    if (stay) requestAnimationFrame(() => { out.scrollTop = out.scrollHeight })
}
let wanted = ""
/** Asks for what the open commands print, and for no others. */
export function looks(view, press) {
    const calls = watched?.isConnected && watched.calls?.slice(0, 8) || [], key = JSON.stringify(calls.length ? [view.current, calls] : 0)
    if (key !== wanted && view.reach === "Here" && press("prints", {thread:view.current, calls})) wanted = key
}

/** What came out of a step, or the lines of a change with their colours. */
function came_out(row) {
    const out = node("pre", "out")
    // Until all of it is here it says so in the first of the lines whose room it keeps.
    if (row.comes) {
        out.style.minHeight = `min(46vh, ${(row.comes + row.out.split("\n").length) * 20 + 24}px)`
        out.append(node("span", "comes", row.kept ? "See the rest on your computer" : "Loading more"))
    }
    if (row.changed) out.append(...row.out.split("\n").map(line => node("span", {"+":"added", "-":"less", "@":"where"}[line[0]], line + "\n")))
    else out.append(row.out)
    return out
}

function step(row, press, open, thread) {
    const item = node("div", row.wrong ? "step wrong" : "step")
    const head = button("", () => row.thread ? open(row.thread) : press("unfold", {thread, row:row.id}))
    if (row.bare) head.disabled = true
    else if (!row.thread) head.ariaExpanded = String(row.open)
    head.append(node("span", "", row.verb), node("span", "clip", row.thing), node("span", "", row.times), ...lines(row.lines), node("span", "came clip", row.result))
    item.append(head)
    if (row.last) item.append(node("pre", "last", row.last))
    if (!row.open || row.bare) return item
    if (row.whole) item.append(node("pre", "whole", row.whole))
    if (row.out) {
        const out = came_out(row)
        item.append(out)
        requestAnimationFrame(() => { if (!row.changed) out.scrollTop = out.scrollHeight })
    } else if (!row.whole && !row.live) item.append(node("small", "", "No output"))
    return item
}

/** How many pages an answer was looked up on, as quiet as its other lines. A tap shows which. */
function reads(row, press, thread) {
    const item = node("div", "reads"), head = button("", () => press("unfold", {thread, row:row.id}))
    head.ariaExpanded = String(row.open)
    head.append(icon("page"), node("span", "clip", row.pages))
    item.append(head)
    for (const it of row.all ?? []) {
        const one = node(it.url ? "a" : "p")
        if (it.url) Object.assign(one, {href:it.url, target:"_blank", rel:"noreferrer"})
        one.append(icon("page"), node("span", "clip", it.name), ...it.site ? [node("small", "clip", it.site)] : [])
        item.append(one)
    }
    if (row.rest) {
        const more = node("details")
        more.append(node("summary", "", row.rest), ...row.not.map(it => node("small", "", it)))
        item.append(more)
    }
    return item
}

// What stands for others: work that stands together, a chapter, steps of a kind, or how many more there are.
function line(row, press, thread) {
    const item = node("div", (row.head ? "head " : "") + (row.wrong ? "step wrong" : "step")), head = button("", () => press("unfold", {thread, row:row.id}))
    if (row.bare) head.disabled = true
    else head.ariaExpanded = String(row.open)
    if (row.sign) head.append(signs(row.sign))
    head.append(node("span", "clip", row.line), node("span", "came", row.result), ...lines(row.lines), row.folds ? icon("open", "arrow") : "")
    item.append(head)
    // A thought has as much room as it needs. One reads on in it with the page.
    if (row.whole) item.append(node("pre", "whole thought", row.whole))
    if (row.out) item.append(came_out(row))
    if (row.more) item.append(node("small", "", "See the rest on your computer"))
    return item
}

// The newest things that it does.
function goes(now) {
    const all = node("div")
    all.append(...now.map(it => {
        const item = node("div", it.wrong ? "step wrong" : "step"), head = button("", () => {})
        head.disabled = true
        head.append(it.wrong ? signs("cross") : "", node("span", "clip", it.says), node("span", "came", it.wrong))
        item.append(head)
        return item
    }))
    return all
}

// How it went, and an empty place while it goes on.
function signs(sign) {
    return sign === "cross" ? icon("plus", "cross") : sign === "check" ? icon("check") : node("i")
}

// What one agent said to another, or several that help with one work.
function passed(row, press, thread, open) {
    const item = node("div", row.job ? "step passed job" : "step passed")
    if (row.job) {
        const head = button("", () => crew(row.id, press, open))
        head.append(row.sign ? signs(row.sign) : sign(row.asks ? "asks" : "waits"), node("span", "clip", row.job), node("span", "came", row.result), icon("open", "arrow"))
        item.append(head)
    }
    for (const it of row.passed ?? []) {
        const between = node("span", "between")
        between.append(node("span", "clip", it.between), ...it.more ? [node("span", "", " " + it.more)] : [])
        const line = [node("span", "", it.answer ? "\u2190" : "\u2192"), between, node("span", "came clip", it.says)]
        const head = row.job ? node("p") : button("", () => row.opens ? press("unfold", {thread, row:row.id}) : shownNow.letters && letters(press))
        if (row.opens) head.ariaExpanded = String(row.open)
        head.append(...line)
        item.append(head)
        if (it.stands) {
            const how = node("small", "under", it.stands)
            if (it.cancels) how.append(button("Cancel", () => press("take_back", {thread, item:it.cancels})))
            item.append(how)
        }
        for (const late of it.late ?? []) {
            const how = node("small", "under", late.says)
            how.append(button("Cancel", () => press("take_back", {thread, item:late.cancels})))
            item.append(how)
        }
    }
    if (row.out) item.append(node("pre", "out", row.out))
    if (row.note || row.again) item.append(under(row, press, thread))
    if (row.follows) item.append(button(row.follows, () => shownNow.letters && letters(press, row.among && row), "follows"))
    return item
}

/** Completed first looks by talk, row and file. Only a reply can say that there is no picture. */
const firsts = new Map(), near = new Set(), has = /\.(png|jpe?g|gif|webp|bmp|ico|svg|html?)$/i
let pending = new Set()
const place = (...of) => JSON.stringify(of)
// Whatever came into sight once is asked for, and nothing else.
const sight = new IntersectionObserver(all => {
    for (const {isIntersecting, target} of all) if (isIntersecting) {
        sight.unobserve(target)
        near.add(target)
    }
    peek()
})
/** Asked beside the box, which never waits for a picture. */
let loads
export const loader = it => { loads = it }
function peek() {
    const files = [], away = shownNow && absent(shownNow), why = away ? lies(away) : ""
    for (const tile of near) {
        const at = tile.place
        if (tile.parentElement?.matches(".shot") && !firsts.has(at) && tile.textContent !== why) tile.textContent = why
        if (!tile.isConnected) near.delete(tile)
        else if (firsts.has(at)) {
            near.delete(tile)
            first(tile)
        } else if (shownNow?.reach === "Here" && pending.size < 8 && !pending.has(at)) {
            pending.add(at)
            files.push(JSON.parse(at).slice(1))
        }
    }
    if (files.length) loads({thread:shownNow.current, files})
}
function first(tile) {
    const it = firsts.get(tile.place)
    // The card of a result has no place for what cannot be seen.
    if (tile.matches(".look") && (!it || it.says)) return tile.remove()
    if (!it) return
    if (it.says) {
        tile.textContent = it.says
        return
    }
    // A file can stand in two places. Share its source, never its node.
    firsts.delete(tile.place)
    firsts.set(tile.place, it)
    const item = it.page != null ? site("", it.page) : Object.assign(node("img"), {src:it.src, alt:""})
    if (it.drawing) item.className = "drawing"
    if (it.whole) item.classList.add("whole")
    tile.replaceChildren(item)
    tile.parentElement.classList.add("seen")
}
/** The pictures that an answer names have their places in it. A small one comes for each, and a press shows it large. */
function shots(item, thread, row) {
    for (const tile of item.querySelectorAll(".shot>i")) if (!tile.place) {
        const room = tile.closest(".both") ? [540, 1040] : [1080, 540]
        tile.place = place(thread, row, tile.parentElement.dataset.file, room)
        if (firsts.has(tile.place)) first(tile)
        else sight.observe(tile)
    }
}
export async function came(all = []) {
    const asked = pending
    for (const {thread, row, file, room, picture, drawing, page, says} of all) {
        const at = place(thread, row, file, ...room ? [room] : [])
        if (!asked.has(at)) continue
        let look = page != null ? {page} : room && says ? {says} : null
        if (!look && (picture || drawing)) {
            const image = seen("", picture, drawing)
            const good = await image.decode().then(() => true, () => false)
            // The talk may have changed, even gone away and come back, while the picture opened.
            if (!good || asked !== pending || !asked.has(at)) URL.revokeObjectURL(image.src)
            if (asked !== pending) return
            if (good) look = {src:image.src, drawing:!!drawing, whole:!!drawing || image.naturalWidth < 450 || image.naturalWidth > image.naturalHeight * 2.2}
            else if (room) look = {says:"Can't show this as an image"}
        }
        if (!asked.delete(at)) continue
        firsts.set(at, look)
        if (firsts.size > 60) {
            const [old, value] = firsts.entries().next().value
            if (value?.src) URL.revokeObjectURL(value.src)
            firsts.delete(old)
        }
    }
    if (all.length) peek()
}

/** What came out of a turn and the files it changed: two of them, what one looks at first, and a press shows all.
 * What is only words is a quiet line, and what was made again later is only a name. */
const short = path => path.split(/[\\/]/).pop()
const changed = files => (files || []).map(([path, ...both]) => ({name:short(path), file:path, path, lines:both}))
function thing(it, looks, press, view) {
    // A site of the computer opens there and not on a phone.
    const item = it.url ? node("a", looks) : button("", () => { lower(); look("look", it.name, {thread:view.current, file:it.file}, press) }, looks)
    if (it.url) Object.assign(item, {href:it.url, target:"_blank", rel:"noreferrer"})
    else item.disabled = !it.file || !view.owner
    item.append(icon(it.kind === "Page" ? "page" : it.lines ? "changes" : "files"), node("span", "clip", it.name), ...lines(it.lines))
    if (looks !== "old") item.append(node("small", "clip", it.path || it.fact))
    return item
}
/** What a turn was for, or who waits for an answer: what it looks like, and under that its name, what it is and one way to it. */
function result(name, kind, sign, opens) {
    const item = button("", opens, "result"), says = node("span", "says")
    says.append(sign, node("b", "clip", name), node("small", "clip", kind), ...opens ? [node("span", "opens", "Open")] : [])
    item.disabled = !opens
    item.append(says)
    return item
}
function main(row, it, press, view) {
    const opens = it.url ? () => window.open(it.url, "_blank", "noreferrer") : view.owner && it.file && (() => { lower(); look("look", it.name, {thread:view.current, file:it.file}, press) })
    const card = result(it.name, it.kind, icon(it.kind === "Page" ? "page" : "files"), opens || null)
    if (!it.url && view.owner && has.test(it.file)) {
        const tile = icon(it.kind === "Page" ? "page" : "files", "look"), pixels = /\.(png|jpe?g|gif|webp|bmp)$/i.test(it.file)
        tile.inert = true
        tile.place = place(view.current, row.id, it.file, ...pixels ? [[1080, 1620]] : [])
        card.prepend(tile)
        if (firsts.has(tile.place)) first(tile)
        else sight.observe(tile)
    }
    return card
}
/** Under the words of Nova: each session that they name and that only the person can let go on. */
function waiting(row, press) {
    const all = node("div", "waits-here"), whole = opened.has(row.id), more = row.waits.length - 3
    all.append(...row.waits.slice(0, whole ? undefined : 3).map(it => result(it.name, it.asks, sign("asks"), () => press("open", {thread:it.thread}))))
    if (more > 0 && !whole) all.append(button(more + " more", () => {
        opened.add(row.id)
        all.replaceWith(waiting(row, press))
    }, "more"))
    return all
}
function made(row, press, view) {
    const its = row.made.find(it => it.main)
    if (its) {
        const all = node("div", "made main"), one = (it, looks) => thing(it, looks, press, view)
        const others = row.made.filter(it => it !== its), files = changed(row.files).filter(file => !row.made.some(it => !it.old && it.file && short(it.file) === file.name))
        const rest = [...others.filter(it => !it.old), ...files, ...others.filter(it => it.old)]
        all.append(main(row, its, press, view))
        if (rest.length) all.append(button(rest.length + " more", () => sheet("Files", ...rest.map(it => one(it, "row"))), "more"))
        return all
    }
    const all = node("div", "made"), live = row.made.filter(it => !it.old), one = (it, looks) => thing(it, looks, press, view)
    const files = changed(row.files).filter(file => !live.some(it => it.file && short(it.file) === file.name))
    const things = [...live, ...files], names = things.length ? things : row.made
    const seen = it => (it.url || has.test(it.file)) && !it.old, few = [...names.filter(seen), ...names.filter(it => !seen(it))].slice(0, 2)
    const tiles = few.filter(seen), words = few.slice(tiles.length)
    if (few.length > 1 && tiles.length || tiles[0]?.file) all.classList.add("many")
    all.append(...tiles.map(it => {
        const item = one(it, "one"), tile = item.querySelector("i")
        if (!it.url && view.owner) {
            tile.inert = true
            tile.place = place(view.current, row.id, it.file)
            if (firsts.has(tile.place)) first(tile)
            else sight.observe(tile)
        }
        return item
    }))
    let end = all
    if (words.length) {
        end = tiles.length ? node("div", "ends") : all
        end.append(...words.map(it => one(it, "old")))
        if (tiles.length) all.append(end)
    }
    if (names.length > few.length) end.append(button(names.length - few.length + " more", () => sheet("Files", ...[...things, ...row.made.filter(it => it.old)].map(it => one(it, "row"))), "more"))
    return all
}
/** The rows of which all is shown. */
const opened = new Set()

function files(row, press, view) {
    const all = changed(row.files), sum = at => all.reduce((sum, it) => sum + it.lines[at], 0)
    const item = button("", () => sheet("Changes", ...all.map(it => thing(it, "row", press, view))), "changed")
    item.append(node("span", "clip", all.length > 1 ? all.length + " files" : all[0].name), ...lines([sum(0), sum(1)]))
    return item
}

function draw(row, old, view, press, open) {
    const thread = view.current
    if (row.html) {
        const was = old?.querySelector(":scope>.waits-here"), key = JSON.stringify(row.waits)
        was?.remove()
        const item = answer(row, old)
        if (row.waits?.length) {
            const all = was?.key === key ? was : waiting(row, press)
            all.key = key
            item.append(all)
        }
        if (view.owner) shots(item, thread, row.id)
        // A file that it names opens here, for whom the computer belongs to.
        if (view.owner) item.onclick = ({target}) => {
            const it = target.closest("[data-file]"), file = it?.dataset.file
            if (file) look("look", file.split(/[\\/]/).pop(), {thread, file, ...it.matches(".shot") && {shot:true}}, press)
        }
        return item
    }
    if (row.pages) return reads(row, press, thread)
    if (row.line) return line(row, press, thread)
    if (Array.isArray(row.now)) return goes(row.now)
    if (row.verb != null) return step(row, press, open, thread)
    if (row.passed || row.job) return passed(row, press, thread, open)
    if (row.made) return made(row, press, view)
    if (row.files && !("by" in row)) return files(row, press, view)
    if (row.shared) return shared(row, view, press)
    if (row.fold) {
        const fold = button("", () => press("unfold", {thread, row:row.id}), row.wrong ? "worked wrong" : "worked")
        fold.ariaExpanded = String(row.open)
        fold.append(row.wrong ? signs("cross") : "", node("span", "clip", row.fold), icon("open", "arrow"), node("span", "came", row.result))
        return fold
    }
    if (row.asked) {
        const item = node("p", "asked"), words = node("span", "", row.asked + " ")
        if (row.wants) words.append(node("code", "", row.wants), " ")
        words.append(node("b", "", row.answer ?? "No answer"), node("small", "", row.note))
        if (row.answer) item.append(icon("check"))
        item.append(words)
        return item
    }
    return "text" in row ? said(row, press, thread) : node("p", "note", row.note)
}

/** What was put aside, as one line over the box: what it is about and how far one got. A press brings all of it back. */
export function aside(asks, press) {
    const [one] = asks, ticks = asks.length === 1 && one.ticks?.length, says = asks.length > 1 ? asks.length + " questions" : one.text
    const item = button("", () => press("aside", {asks:asks.map(row => row.ask), aside:false}), "aside")
    item.ariaExpanded = "false"
    item.append(sign("asks"), node("span", "clip", says + (asks.length === 1 && one.wants ? " " + one.wants : "")), node("small", "", ticks ? ticks + " picked" : ""))
    return item
}

/** What an agent asks, over the box, and how many more it asks after that. All of them are put aside together. */
export function question(row, asks, press) {
    const more = asks.length - 1
    const item = node("div", "question"), all = node("div", "answers"), head = node("h3"), ticks = new Set(row.ticks)
    const less = button("", () => press("aside", {asks:[row, ...asks.filter(it => it !== row)].map(it => it.ask), aside:true, ...row.many ? {ticks:[...ticks]} : {}}), "minimize")
    less.ariaLabel = less.title = "Minimize"
    if (row.choices.length !== 2 || row.many || row.notes.some(Boolean)) all.classList.add("tall")
    head.append(sign("asks"), node("span", "", row.text), node("small", "", more ? more + " more" : ""), less)
    item.append(head, node("p", "why", row.why), node("pre", "", row.wants || ""))
    const give = button("Answer", () => press("picks", {ask:row.ask, picks:[...ticks].sort((a, b) => a - b)}), "main")
    give.hidden = !ticks.size
    all.append(...row.choices.map((label, index) => {
        const answer = button(label, () => {
            if (!row.many) return press("choose", {ask:row.ask, index})
            ticks.delete(index) || ticks.add(index)
            answer.ariaChecked = String(ticks.has(index))
            give.hidden = !ticks.size
        }, index || all.classList.contains("tall") ? "plain" : "main")
        if (row.many) {
            answer.setAttribute("role", "checkbox")
            answer.ariaChecked = String(ticks.has(index))
        }
        answer.append(node("small", "", row.notes[index]))
        return answer
    }), ...row.many ? [give] : [])
    if (row.always) {
        // A yes that counts for more than this once is a step further away.
        const always = button(row.always, () => { lower(); press("picks", {ask:row.ask, picks:[2]}) })
        const dots = button("", () => sheet(row.text, always), "dots")
        dots.ariaLabel = "More"
        all.classList.add("dotted")
        all.append(dots)
    }
    item.append(all)
    return item
}

// Who helps with it, and what runs on behind: one line for all, and a press shows each, who needs the person first.
let watched
function helper(it, thread, press, open) {
    const item = node("div", "helper"), what = button("", () => { lower(); open(it.thread) }), first = node("span", "clip", it.name), end = node("span", "edge")
    what.disabled = !it.thread
    const gone = it.gone && absent(shownNow), says = node("small", it.state === "asks" ? "clip calls" : "clip", gone ? "" : it.says)
    if (gone) says.append(asleep(gone))
    if (it.role) first.append(node("small", "", it.role))
    end.append(it.stopping ? "Stopping" : it.took || (gone ? ago(gone.seen) : time(it.since, true)))
    what.append(who(it.agent, gone && ["working", "waits"].includes(it.state) ? "asleep" : it.state), first, end, says)
    if (it.ran && !gone) what.append(node("small", "ran clip", it.ran))
    item.append(what)
    if ((it.call || it.turn) && !it.stopping) {
        const stop = button("", () => it.call ? press("stop_call", {thread, call:it.call}) : press("halt", {thread:it.turn}), "halt")
        stop.ariaLabel = "Stop " + it.name
        item.append(stop)
    }
    if (it.next.length) {
        const ways = node("div", "ways"), does = without => press("goes_on", {thread, helper:it.thread, without})
        ways.append(...it.next.map((says, n) => Object.assign(button(says, () => does(n > 0)), {ariaLabel:says + ": " + it.name})))
        item.append(ways)
    }
    return item
}
/** What stands in a sheet as it is now. `has`: the rows for it, or nothing once that is gone. */
function live(called, looks, has) {
    watched = Object.assign(node("div", looks), {of:shownNow.current, has, called})
    sheet(called(shownNow), watched)
    lives(shownNow)
}
function lives(view) {
    if (!watched?.isConnected) return watched = undefined
    const all = watched.of === view.current && watched.has(view)
    if (all) {
        watched.previousSibling.textContent = watched.called(view)
        return keep(watched, all)
    }
    lower()
    watched = undefined
}
/** All who help, or those of one block in the talk, as they stand now. */
const crew = (from, press, open) => live(() => "Helpers", "helpers", view => {
    const all = from ? view.rows.find(row => row.id === from)?.crew : view.helping?.all, ran = !from && view.helping?.ran
    return all && [...ran ? [["ran", ran, () => node("small", "ran", ran)]] : [],
        ...all.map(one => [one.call || one.thread || one.name, one, () => helper(one, view.current, press, open)])]
})

/** The commands that run, each with what it prints and its own Stop. One that ends stays, because somebody reads it. */
function running(behind, press) {
    let all = []
    live(() => "Output", "running", view => {
        const now = view.runs?.[behind ? "behind" : "front"] ?? []
        all = [...all.map(it => now.find(one => one.call === it.call) ?? {...it, since:null, stops:false, note:""}), ...now.filter(one => !all.some(it => it.call === one.call))]
        watched.calls = now.map(it => it.call)
        return all.map(it => {
            it = {...it, prints:view.prints?.[it.call] || it.prints || ""}
            all[all.findIndex(one => one.call === it.call)] = it
            return [it.call, it, old => {
                const same = JSON.stringify({...it, prints:""})
                const item = old?.same === same ? old : node("div", "one")
                if (item !== old) {
                    const stop = button("", () => press("stop_call", {thread:view.current, call:it.call}), "halt")
                    stop.ariaLabel = "Stop " + it.is
                    const head = node("div", "runs"), out = node("pre", "out prints")
                    item.same = same
                    out.tabIndex = 0
                    head.append(node("pre", "is", it.is), node("span", "", it.note), it.since ? time(it.since, true) : "", it.stops ? stop : "")
                    item.append(head, out)
                }
                printed(item.lastChild, it.prints)
                return item
            }]
        })
    })
    looks(shownNow, press)
}

/** All that agents said to each other in this work. A press on one goes to where it stands. */
let seek
/** Whose messages one reads: of the session that was in front, those of one block, or of one of those who wrote or heard some. */
let only = {}
const block = ({rows, current}) => only.of === current && rows.find(row => row.among && row.id === only.row)
const heard = view => {
    const {letters:it, current} = view, of = block(view)
    if (of) return it.all.filter(one => one.of.includes(current) && one.of.some(id => of.among.who.includes(id)))
    return it.who.some(([id]) => id === only.who) && only.of === current ? it.all.filter(one => one.of.includes(only.who)) : it.all
}
function whose(view) {
    const line = node("div", "whose")
    line.append(...[[undefined, "Everyone"], ...view.letters.who].map(([id, name]) => {
        const one = button(name, () => {
            only = {of:view.current, who:id === only.who ? undefined : id}
            lives(shownNow)
            newest()
        })
        one.ariaPressed = String(heard(view) === view.letters.all ? !id : id === only.who)
        return one
    }))
    return line
}
const newest = () => { const body = el("sheet").querySelector("section>div"); body.scrollTop = body.scrollHeight }
function letters(press, row) {
    if (row) only = {of:shownNow.current, row:row.id}
    else if (only.row) only = {}
    const says = view => {
        if (block(view)) return block(view).follows
        const some = heard(view)
        return some === view.letters.all ? view.letters.says : some.length + (view.letters.older ? "+" : "") + (some.length === 1 && !view.letters.older ? " message" : " messages")
    }
    live(says, "letters", view => { const {letters:it, current:thread} = view; return it && [
        ...it.who.length ? [["whose", [it.who, only], old => {
            const line = whose(view)
            // The one that was chosen is in sight.
            const at = old?.scrollLeft ?? 0
            requestAnimationFrame(() => {
                const one = line.querySelector("[aria-pressed=true]")
                if (one) line.scrollLeft = Math.max(one.offsetLeft + one.offsetWidth + 8 - line.clientWidth, Math.min(at, one.offsetLeft - 8))
            })
            return line
        }]] : [],
        ...(block(view) ? block(view).among.older : it.older) ? [["older", "", () => button("Show earlier", () => press("older_letters", {thread}), "older")]] : [],
        ...heard(view).map(one => [one.id + one.answer, one, () => {
            const line = button("", () => { lower(); seek = one.item; press("letter", {thread, id:one.id, answer:one.answer}) }), head = node("span", "clip", one.between)
            line.disabled = !one.there
            head.prepend(node("span", "", one.answer ? "\u2190 " : "\u2192 "))
            line.append(node("time", "", one.at), head, node("small", "", one.note), node("small", "clip", one.says))
            return line
        }])] })
    newest()
}

function helping(view, press, open) {
    const it = view.helping
    lives(view)
    // What the session itself does has the clock of the line.
    const since = !view.now && it?.since
    keep(el("helping"), it ? [["all", [it.says, it.broke, it.halted, it.asks, it.since, since], () => {
        const line = button("", () => crew(null, press, open))
        line.append(it.asks ? sign("asks") : it.since ? logo(14, "ring") : sign(it.failed ? "stopped" : it.done ? "fresh" : ""), node("span", it.asks ? "calls" : "", it.says),
            node("span", "less", [it.broke, it.halted].filter(Boolean).join(", ")), since ? time(since, true) : "", icon("open", "arrow"))
        return line
    }]] : [])
}

/** What only runs on is a small sign, and none of those who help. */
function quiet(view, press) {
    const it = view.runs?.says
    keep(el("runs"), it ? [["all", it, () => {
        const sign = button("", () => running(true, press))
        sign.append(icon("terminal"), node("span", "", it))
        return sign
    }]] : [])
}

/** What was said to a helper and waits in its session. */
function told(it, press) {
    const line = node("div", "told")
    line.append(node("span", "clip", it.says), node("span", "", it.note), button("Cancel", () => press("take_back", {thread:it.from, item:it.item})))
    return line
}
let shownNow

/** The rows of the talk, and over the box what goes on now. */
export function talk(view, thread, press, open, changed) {
    // The worker can drop a request when another talk is in front or the connection is gone.
    if (changed || view.reach !== "Here" && pending.size) pending = new Set()
    if (changed) {
        sight.disconnect()
        near.clear()
    }
    // What was missing can be there again for who comes back, and when the computer does.
    const back = view.reach === "Here" && shownNow?.reach !== "Here"
    if (changed || back) for (const [at, it] of firsts) if (it?.says) firsts.delete(at)
    if (back) for (const tile of history.querySelectorAll(".shot>i")) if (tile.place && !firsts.has(tile.place)) sight.observe(tile)
    shownNow = view
    // Who shut again what they had opened is where they were: at the end the words go on.
    if (pressed && !pressed.opens && history.scrollHeight - history.clientHeight - history.scrollTop < 1) end()
    const stay = changed || ended()
    older = view.older ? () => press("older") : null
    // Whoever reads further up goes on reading there, whatever comes above or gets smaller.
    // What was pressed is held before all else as long as it is in sight. It can be made anew, so it is found by its name.
    const seen = stay ? [] : [...history.children].filter(item => item.key && item.offsetTop + item.offsetHeight > history.scrollTop && item.offsetTop < history.scrollTop + history.clientHeight)
    const line = seen.find(item => item.key === pressed?.key) ?? seen[0], held = line?.key, top = line?.getBoundingClientRect().top
    const asks = view.rows.filter(row => row.choices?.length), ask = asks.find(row => !row.aside)
    const rows = [], all = view.rows.filter(row => !row.choices?.length)
    const last = all.findLast(row => row.follows)
    for (let [n, row] of all.entries()) {
        // Only the last of what agents said leads to all of it.
        if (row.follows && row !== last) row = {...row, follows:null}
        const next = all[n + 1], is_files = it => it?.files && !("by" in it) && !it.made
        // The files of a turn stand in the row of what came out of it.
        if (row.made && !row.inside && is_files(next)) row = {...row, files:next.files}
        else if (is_files(row) && all[n - 1]?.made && !all[n - 1].inside) continue
        rows.push([row.id, row, old => {
            const item = draw(row, old, view, press, open)
            if (row.inside) item.dataset.inside = row.inside
            return item
        }])
    }
    if (!rows.length && thread?.new) rows.push(["empty", "", () => {
        const start = node("div", "empty")
        start.append(logo(64))
        return start
    }])
    if (!rows.length && !thread?.new && view.reach !== "Here") rows.push(["empty", "away", () =>
        node("p", "empty", "This session isn't on this phone yet. It loads when your computer is back online.")])
    if (changed) replace(history)
    keep(history, rows)
    helping(view, press, open)
    quiet(view, press)
    peek()
    keep(el("told"), (view.helper?.told || []).map(it => [it.item, it, () => told({...it, from:view.helper.from}, press)]))
    const now = view.reach === "Here" && view.now
    const front = !!view.runs?.front.length
    // Until its plan opens nobody works: nothing moves, and no second is counted.
    const limit = now?.[2] === "limit"
    keep(el("now"), now ? [["now" + front + limit, now, old => {
        const item = old ?? (front ? button("", () => running(false, press), "now") : node("div", "now"))
        if (!old) item.append(...limit ? [sign("limit")] : [logo(16, now[2]), time(now[0])], node("span", "clip"))
        if (!limit) {
            item.firstChild.dataset.busy = now[2]
            item.children[1].dataset.since = now[0]
        }
        item.lastChild.textContent = now[1]
        return item
    }]] : view.reach === "Here" && view.later ? [["later", view.later, () => {
        const [decision, says, not] = view.later, item = node("div", "now later")
        item.append(sign("limit"), node("span", "clip", says), button(not, () => press("stays", {thread:view.current, decision})))
        return item
    }]] : [])
    keep(el("tray"), ask ? [["ask", [ask, asks.length, view.reach], () => {
        const item = question(ask, asks, press)
        if (view.reach !== "Here") item.querySelectorAll("button:not(.minimize)").forEach(button => button.disabled = true)
        return item
    }]] : asks.length ? [["aside", asks, () => aside(asks, press)]] : [])
    const found = seek && [...history.children].find(item => item.key?.startsWith(seek))
    if (found) {
        seek = undefined
        bottom = false
        found.scrollIntoView({block:"center"})
    } else if (stay) end()
    else {
        const now = held && [...history.children].find(item => item.key === held)
        if (now) history.scrollTop += now.getBoundingClientRect().top - top
    }
    if (changed) stands = undefined
    places()
}
