import {button, el, icon, node, sign} from "./kit.mjs"

const history = el("history"), unfolded = new Set()
function said(line, about, view, press, open) {
    const row = node("div", "tells")
    if (line.text) row.append(line.thread ? button(line.text, () => open(line.thread)) : node("span", "", line.text))
    const acts = node("span", "acts")
    for (const [name, act] of line.acts) {
        const item = button(name, () => press("plan", {act}), act.start ? "main" : "")
        item.ariaLabel = about ? name + ": " + about : name
        item.disabled = view.reach !== "Here"
        acts.append(item)
    }
    if (line.acts.length) row.append(acts)
    return row
}

function step(it, n, ...rest) {
    const item = node("li")
    item.dataset.state = it.state
    const limit = it.state === "waiting for the plan limit to reset"
    item.classList.toggle("under-way", limit || it.state === "running")
    item.classList.toggle("out-of-plan", limit)
    // One that is to come has its number, as in the window.
    const state = it.state === "stopped" ? node("span", "stopped") : it.state === "needs you" ? sign("asks") :
        it.state === "done" ? icon("check") : it.state === "proposed" ? icon("plus") : it.state === "running" ? sign("working") :
        limit ? sign("limit") : node("span", "", n)
    const place = node("span", "sign")
    place.append(state)
    if (it.state) {
        place.setAttribute("role", "img")
        place.ariaLabel = it.state
    }
    const words = node("div")
    if (it.whole) {
        // Agents write a whole paragraph: its name stands there, and a press shows the rest.
        const more = node("details")
        more.open = unfolded.has(it.id)
        more.ontoggle = () => more.open ? unfolded.add(it.id) : unfolded.delete(it.id)
        more.append(node("summary", "", it.words), node("p", "whole", it.whole), ...it.done_when ? [node("small", "", "Done when " + it.done_when)] : [])
        words.append(more)
    } else {
        words.append(node("p", "", it.words))
        if (it.done_when) words.append(node("small", "", "Done when " + it.done_when))
    }
    words.append(...it.lines.map(line => said(line, it.words, ...rest)))
    item.append(place, words)
    return item
}

// A line above the box says how far the plan is. A press shows its steps in place of the talk.
let reading, place, footing, head
export function plan(view, press, open, changed) {
    const it = view.plan
    const page = el("plan")
    const shows = !!it && reading === view.current
    if (changed) place = undefined
    if (page.hidden === shows) {
        if (shows && !changed) place = history.scrollHeight - history.clientHeight - history.scrollTop < 48 ? undefined : history.scrollTop
        page.hidden = !shows
        history.hidden = shows
        if (!shows) history.scrollTop = place ?? history.scrollHeight
    }
    const line = el("doing")
    line.hidden = !it
    el("foot").hidden = !shows
    line.onclick = () => {
        reading = shows ? null : view.current
        plan(view, press, open)
        if (!shows) page.scrollTop = 0
    }
    if (!it) return
    line.ariaExpanded = String(shows)
    const top = JSON.stringify([shows, it.line, it.heard, it.marks])
    if (head !== top) {
        const has = state => it.marks.some(it => it.startsWith(state)), done = it.marks.filter(it => it === "done").length
        line.ariaLabel = shows ? "Back to session" : it.heard
        line.replaceChildren(...shows ? [] : has("needs") ? [sign("asks")] : has("stopped") ? [sign("stopped")] : [],
            node("span", "clip", shows ? "Back to session" : it.line), shows || !done ? "" : node("small", "", done + " of " + it.marks.length))
        head = top
    }
    if (!shows) return
    const foot = JSON.stringify([it.foot, view.reach])
    if (footing !== foot) el("foot").replaceChildren(said(it.foot, "", view, press, open))
    footing = foot
    if (!page.firstChild) page.append(node("h2"), node("p"), node("ol"))
    const [title, why, steps] = page.children
    if (title.textContent !== it.title) title.textContent = it.title
    page.ariaLabel = it.title || "Plan"
    if (why.textContent !== it.why) why.textContent = it.why
    // A step that says something new does not take the button of another one from under the finger.
    for (const [i, row] of it.steps.entries()) {
        const now = JSON.stringify([row, view.reach, view.current])
        const old = steps.children[i]
        if (old?.now === now) continue
        const item = step(row, i + 1, view, press, open)
        item.now = now
        const held = old?.contains(document.activeElement) && document.activeElement.textContent
        if (old) old.replaceWith(item)
        else steps.append(item)
        if (held) ([...item.querySelectorAll("button")].find(it => it.textContent === held) || page).focus({preventScroll:true})
    }
    while (steps.childElementCount > it.steps.length) steps.lastChild.remove()
}
