import {replies} from "./input.mjs"
import {ago, button, el, icon, keep, logo, lower, node, sheet, shut, sign, slides} from "./kit.mjs"
import {entry, title} from "./list.mjs"

const NONE = ["", "Nobody works now.", "Nothing yet. When you say in a session how you want something, it stands here.", "Nothing is done yet today."]
const SENT = 4
let only = null, moved = 0, shape, again, pressed, tell
const place = key => [...el("cards").children].find(item => item.key === key)

// Nobody has read what came under the finger this moment.
el("control").addEventListener("click", event => {
    const now = performance.now()
    pressed = {key:[...el("cards").children].find(item => item.contains(event.target))?.key, until:now + 1000}
    if (now - moved > 350) return
    event.stopPropagation()
    event.preventDefault()
}, true)
el("control").addEventListener("scroll", shut, {passive:true})

for (const [n, item] of [...el("counts").children].entries()) {
    item.onclick = () => {
        const was = only
        only = only === n ? null : n
        // What was sent is asked for as long as it shows.
        if (only === SENT || was === SENT) tell("sent", {on:only === SENT})
        el("control").scrollTop = 0
        again()
    }
}

/** Another page is in front: next time all of it is there again. */
export function away() {
    if (only === SENT) tell("sent", {on:false})
    only = null
}

function page(url, words, cls) {
    const link = node("a", cls, words)
    link.href = url
    link.target = "_blank"
    link.rel = "noreferrer"
    return link
}

/** An answer goes only to a computer that is there, also out of a sheet that was open before. */
function waits() {
    for (const goes of el("sheet").querySelectorAll(".goes")) goes.inert = el("control").dataset.reach !== "Here"
}

/** What a button of a card does. It says which card was read. */
function answers(row, press) {
    const tell = (button, more) => press("press", {at:row.at, seen:row.seen, button, ...more})
    return it => () => {
        if (it.writes) {
            // A thread can ask again, and that is another question.
            const to = row.at + " " + row.what, form = node("form"), words = node("textarea"), send = node("button", "main goes", it.writes[1])
            words.value = replies.all[to] ?? it.writes[0]
            words.rows = 5
            words.ariaLabel = it.words
            words.oninput = () => {
                replies.write(to, words.value)
                send.disabled = !words.value.trim()
            }
            send.disabled = !words.value.trim()
            form.onsubmit = event => {
                event.preventDefault()
                if (press("reply", {at:row.at, seen:row.seen, button:it.n, text:words.value})) lower()
            }
            form.append(words, send)
            sheet(row.notice?.what ?? row.what, form)
            waits()
            return words.focus({preventScroll:true})
        }
        if (!it.final) return tell(it.n)
        sheet(it.words + "? Nobody can take that back.", button(it.words, () => { if (tell(it.n, {sure:true})) lower() }, "alert goes"),
            button("Not now", lower))
        waits()
    }
}

function line(row, press) {
    const item = button("", () => press("turn", {at:row.at}), "entry")
    const under = node("small", "clip")
    under.append(node("b", "", row.who), " ", row.about)
    item.append(node("span", "clip", row.what), edge(row.goes ? "On its way" : row.then == null ? "" : ago(row.then)), under)
    item.ariaExpanded = "false"
    const does = answers(row, press)
    const short = row.short.map(([n, words], at) => button(words, () => { shut(); does({n})() }, at ? "" : "main")).reverse()
    return slides(item, ...short)
}

/** What needs the person, with the same words and answers as its card and its message on a computer. */
function notice(row, press) {
    const it = row.notice, item = node("article", "card notice"), does = answers(row, press), open = () => press("turn", {at:row.at})
    const head = row.talk ? node("div", "head") : button("", open, "head"), top = node("small", "told")
    top.append(sign(it.sign), node("span", "clip", it.who), node("span", "clip place", it.place), ago(it.then))
    if (!row.talk) head.ariaExpanded = "false"
    head.append(top, node("h3", "", it.what), node(it.runs ? "pre" : "p", "", it.more))
    const all = node("div", "replies")
    all.append(...it.answers.map((one, at) => {
        const cls = one.main ? "main" : at && at === it.answers.length - 1 ? "later" : ""
        const tap = one.turns ? open : one.at ? () => press("press", {at:one.at, seen:one.seen, button:one.n}) : does(one)
        const reply = one.url ? page(one.url, one.words, cls) : button(one.words, tap, cls)
        if (one.elsewhere) reply.disabled = true
        return reply
    }))
    item.append(head, all)
    return item
}

function shows(it) {
    if (!it) return []
    if (it.command) return [node("pre", "", it.command)]
    if (it.many) {
        const all = node("ul")
        all.append(...it.many.map(([from, what, url]) => {
            const one = node("li")
            one.append(node("b", "", from + " "), url ? page(url, what) : what)
            return one
        }))
        return [all]
    }
    const words = node("p", "letter", it.words)
    words.onclick = () => words.classList.add("whole")
    return [words, node("small", "", it.answer?.[0] ?? it.by), node("p", "letter own", it.answer?.[1])]
}

function card(row, press) {
    const it = row.card, item = node("article", "card"), does = answers(row, press)
    const head = button("", () => press("turn", {at:row.at}), "head")
    head.ariaExpanded = "true"
    const from = node("small", "clip", it.from)
    if (it.then != null) from.append(ago(it.then, "behind"))
    head.append(from, node("h3", "", it.title))
    const why = node("p", "why")
    why.append(it.why[0], node("b", "", it.why[1]), it.why[2])
    const lines = node("p", "lines")
    if (it.lines) lines.append(...it.lines.map((n, at) => n ? node("span", at ? "less" : "more", (at ? "-" : "+") + n) : ""))
    const draw = one => {
        const cls = one.quiet ? "" : one.main && one.ticked == null || one.ticked ? "main" : "plain"
        const press = one.url ? page(one.url, one.words, cls) : button(one.words, does(one), cls)
        if (one.elsewhere) press.disabled = true
        if (one.ticked != null) {
            press.setAttribute("role", "checkbox")
            press.ariaChecked = String(one.ticked)
        }
        press.append(node("small", "", one.elsewhere ? "On your computer" : one.note))
        return press
    }
    const all = node("div", it.tall ? "answers tall" : "answers"), rest = node("div", "rest")
    if (!it.busy) {
        all.append(...it.buttons.filter(one => !one.quiet).map(draw))
        if (it.buttons.some(one => one.ticked)) all.append(button("Answer", () => press("ticked", {at:row.at, seen:row.seen}), "main"))
        rest.append(...it.buttons.filter(one => one.quiet).map(draw))
    }
    item.append(head, why, lines, ...it.speaks.map(words => node("p", "why", words)), ...shows(it.shows),
        node("p", "came", it.came), node("small", "", it.busy ? "On its way" : ""), all, rest)
    return item
}

/** The quiet buttons are one row. What has no room in it, the last ones first, stands under the dots. */
function one_row(item) {
    const rest = item.querySelector(".rest"), under = []
    let dots
    while (rest.offsetHeight > 60 && rest.childElementCount > 1) {
        if (!dots) {
            rest.append(dots = button("", () => sheet(item.querySelector("h3").textContent, ...under), "dots"))
            dots.ariaLabel = "More"
        }
        const last = dots.previousSibling
        last.addEventListener("click", lower, true)
        under.unshift(last)
        last.remove()
    }
}

function just(it, press) {
    const row = node("div", "just")
    row.setAttribute("role", "status")
    row.append(node("span", "clip", it.title), icon("check"), node("span", "clip", it.chose))
    if (it.undo) row.append(button("Undo", () => press("undo", {just:it.just})))
    return row
}

function edge(time) {
    const end = node("span", "edge")
    end.append(time)
    return end
}

function plain(name, about, time, tap) {
    const item = typeof tap === "string" ? page(tap, "", "entry") : button("", tap, "entry")
    item.disabled = !tap
    item.append(node("span", "clip", name), edge(time), node("small", "clip", about))
    return item
}

/** What happens by itself: when, how it went, and a switch. */
function routine(row, press) {
    const item = node("section", "task"), text = node("div"), sub = node("small")
    const next = !row.paused && row.next && new Date(row.next).toLocaleString(undefined, {weekday:"short", hour:"numeric", minute:"2-digit"})
    sub.append(next || row.when)
    // How the last one went, when that was wrong.
    if (row.runs[0]?.[0] === "wrong") sub.append(node("span", "alert", ". " + row.runs[0][1]))
    text.append(node("h3", "", row.name), sub)
    const change = button("", () => press("pause", {routine:row.id, revision:row.revision, paused:!row.paused}), "switch")
    change.setAttribute("role", "switch")
    change.ariaLabel = row.name
    change.ariaChecked = String(!row.paused)
    change.disabled = row.revision === "0"
    item.append(text, change)
    return item
}

/** What the person wrote. Where nobody answered one press says that it needs no answer. */
function sent(row, press) {
    const item = plain(row.title || row.line, "", ago(row.then), row.url)
    const under = item.querySelector("small")
    under.append(node("b", "", row.to), row.title ? " " + row.line : "")
    if (!row.due) return item
    const due = node("div", "due")
    due.append(item, button("No answer needed", () => press("settled", {talk:row.talk})))
    return due
}

export function inbox(view, open, press) {
    again = () => inbox(view, open, press)
    tell = press
    const it = view.inbox
    if (!it) return
    for (const [n, item] of [...el("counts").children].entries()) {
        item.ariaPressed = String(only === n)
        item.lastChild.textContent = it.count[n] ?? ""
    }
    const rows = [], put = (key, value, make) => rows.push([key, value, make])
    if (!only) {
        for (const row of it.rows) {
            put(row.at, row, () => row.kind ? title(row.kind, {open:row.open, end:row.count}, () => press("turn", {at:row.at})) :
                row.just ? just(row, press) : row.card ? card(row, press) : row.notice ? notice(row, press) : line(row, press))
        }
        if (it.through != null) put("through", it.through, () => {
            const done = node("div", "through")
            done.append(logo(44), node("p", "", "You are through."))
            const goes = node("small")
            for (const [before, then, behind] of it.through) goes.append(goes.firstChild ? " " : "", before, then == null ? "" : ago(then, "between"), behind)
            if (it.through.length) done.append(goes)
            return done
        })
    }
    if (only === null && it.works.length || only === 1) {
        put("works", "", () => node("h2", "", "In progress"))
        for (const row of it.works) put(row.thread, row, () => {
            const item = entry({...row, id:row.thread, line:row.does}, open)
            item.style.paddingLeft = 20 + Math.min(row.deep, 3) * 16 + "px"
            return slides(item, button("Stop", () => { if (press("halt", {thread:row.thread})) shut() }, "main"))
        })
    }
    if (only === 2) for (const row of it.learned) put(row.text, row, () => plain(row.text, row.from, "", row.thread && (() => open(row.thread))))
    if (only === 3) for (const row of it.done) put(row.at, row, () => plain(row.title, row.about, row.time, row.url || row.thread && (() => open(row.thread))))
    if (only === SENT) {
        const all = it.sent ?? {rows:[], looks:true}, due = all.rows.filter(row => row.due)
        if (due.length) put("no-answer", "", () => node("h2", "", "No answer yet"))
        for (const row of due) put(row.at, row, () => sent(row, press))
        if (due.length && due.length < all.rows.length) put("answered", "", () => node("h2", "", "Sent"))
        for (const row of all.rows) if (!row.due) put(row.at, row, () => sent(row, press))
        if (all.more) put("older", "", () => button("Show more", () => press("older"), "older"))
        if (all.note) put("note", all.note, () => node("p", "quiet", all.note))
        else if (!all.rows.length) put("none", all.looks, () => node("p", "quiet", all.looks ? "Looking for it." : "You sent nothing yet."))
    } else if (only && !(only === 1 ? it.works.length : it.count[only])) put("none", only, () => node("p", "quiet", NONE[only]))
    if (only === 1 && view.routines) {
        put("itself", "", () => node("h2", "", "By itself"))
        for (const row of view.routines) put(row.id, row, () => routine(row, press))
    }
    el("create").hidden = only !== 1 || !view.routines
    el("control").dataset.reach = view.reach
    waits()
    const now = JSON.stringify([only, rows.map(([key, row]) => [key, !!row.card])])
    if (shape && shape !== now) moved = performance.now()
    shape = now
    // The row that was pressed stays under the finger, whatever gets smaller above it.
    const key = performance.now() < pressed?.until && pressed.key, top = place(key)?.getBoundingClientRect().top
    keep(el("cards"), rows)
    const item = place(key), at = item?.getBoundingClientRect()
    if (top != null && at) el("control").scrollTop += at.top - top
    const large = el("cards").querySelector(".card:not(.notice,.fits)")
    if (large) one_row(large)
    large?.classList.add("fits")
    if (item?.matches(".card")) item.scrollIntoView({block:"nearest"})
}
