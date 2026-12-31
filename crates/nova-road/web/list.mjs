import {absent, ago, asleep, button, clock, close, el, icon, keep, lower, node, reduce, sheet, shut, sign, slides, watcher} from "./kit.mjs"

export function entry(thread, open, gone) {
    const item = button("", () => open(thread.id), "entry")
    item.dataset.state = thread.state
    // The sign of its computer says that it is away, and no word does as well.
    const word = it => gone && thread.far && it === "Away" ? "" : it
    const end = node("span", "edge"), under = node("small", "clip", word(thread.line))
    end.append(sign(thread.state), word(thread.stands) || (thread.then == null ? "" : ago(thread.then)))
    if (thread.since != null) {
        const time = node("time")
        time.dataset.since = thread.since
        time.dataset.short = ""
        clock(time, Date.now())
        watcher.observe(time)
        end.lastChild.replaceWith(time)
    }
    if (thread.helpers) under.append(node("span", "", thread.helpers))
    item.append(node("span", "clip", thread.name), end, under)
    if (thread.far) {
        const far = node("small", "far")
<<<<<<< the-base
        far.append(...gone ? [asleep({...gone, nick:thread.far, made:thread.made})] : [node("i", `computer-is ${thread.made}`), thread.far])
||||||| b5c282f18e
        far.append(node("i", thread.laptop ? "laptop" : "monitor"), thread.far)
=======
        far.append(node("i", `computer-is ${thread.made}`), thread.far)
>>>>>>> as-it-was
        item.append(far)
    }
    return item
}

export function computers(others, choose) {
    const items = document.createDocumentFragment()
    items.append(node("h2", "", "Other computers"))
    for (const {id, name, made} of others) {
        const item = button("", () => choose(id), "computer")
        item.type = "button"
<<<<<<< the-base
        item.append(node("i", `computer-is ${made ?? ""}`), node("span", "clip", name))
||||||| b5c282f18e
        item.append(icon("computer", "laptop"), node("span", "clip", name))
=======
        item.append(node("i", "computer-is"), node("span", "clip", name))
>>>>>>> as-it-was
        items.append(item)
    }
    return items
}

/** So many of what is settled stand there at first, and so many more come with each press. */
const FEW = 5, MORE = 10
let settledShown = 0, undo

/** Another name, a group. All that asks for a word of the person. */
export function ask(title, value, label, done) {
    const form = node("form"), input = node("input"), save = node("button", "main", label)
    input.value = value
    input.ariaLabel = title
    input.maxLength = 200
    input.enterKeyHint = "done"
    input.oninput = () => { save.disabled = !input.value.trim() }
    input.oninput()
    form.onsubmit = event => {
        event.preventDefault()
        if (input.value.trim()) done(input.value.trim())
    }
    form.append(input, save)
    sheet(title, form)
    input.focus({preventScroll:true})
    input.select()
}

function actions(row, thread, groups, press) {
    const act = (action, fields) => { if (press(action, {thread:thread.id, ...fields})) lower() }
    const move = (group, create = false) => act("group", {was:thread.in, group, create})
    const rename = () => ask("Name", thread.name, "Save", name => act("rename", {was:thread.name, name}))
    const make = () => ask("New group", "", "Move there", name => move(name, true))
    const destinations = () => sheet("Move to",
        ...thread.in ? [button("Default", () => move(null))] : [],
        ...groups.filter(name => name !== thread.in).map(name => button(name, () => move(name))), button("New group", make))
    shut()
    if (thread.settled) return sheet(thread.name, button("Bring back", () => act("settle", {settled:false})))
    sheet(thread.name, button(thread.pinned ? "Unpin" : "Pin", () => act("pin", {pinned:!thread.pinned})),
        button("Rename", rename), button("Move to a group", destinations),
        button("Settle", () => { if (settle(row, thread, press)) lower() }))
}

function settle(row, thread, press) {
    const at = [...el("sessions").children].filter(item => item !== undo?.status).indexOf(row)
    if (!press("settle", {thread:thread.id, settled:!thread.settled})) return
    // One that asks goes on standing here, as in the window.
    if (thread.settled || thread.state === "asks") return true
    undo?.remove()
    const status = node("div", "settled"), text = node("span", "clip", "Settled " + thread.name)
    text.setAttribute("role", "status")
    status.append(text, button("Undo", () => press("settle", {thread:thread.id, settled:false})))
    undo = {id:thread.id, status, at, remove() { clearTimeout(this.timer); status.remove(); undo = null }}
    return true
}

export function leaves() {
    shut()
    undo?.remove()
}

// Undo stays in the old place while the session goes to Settled.
function receipt(list) {
    if (undo.timer) return
    const {status, at} = undo
    list.insertBefore(status, list.children[at] || null)
    undo.timer = setTimeout(() => {
        close(status)
        if (undo?.status === status) undo = null
    }, 5000)
}

function session(thread, view, open, groups, press) {
    const item = entry(thread, open, absent(view))
    if (!view.owner || thread.new || view.saved) return item
    const more = () => actions(row, thread, groups, press)
    const done = button(thread.settled ? "Bring back" : "Settle", () => { if (settle(row, thread, press)) shut() }, "main")
    const row = slides(item, button("More", more), ...thread.state === "asks" ? [] : [done])
    item.oncontextmenu = event => { event.preventDefault(); more() }
    return row
}

export function title(label, line, toggle) {
    const head = node("h2"), fold = button("", toggle, "fold")
    fold.ariaExpanded = String(line.open)
    fold.append(node("span", "clip", label), icon("open", "arrow"), node("span", line.asks && !line.open ? "calls" : "", line.end))
    head.append(fold)
    return head
}

let again
export function sessions(view, open, choose, press) {
    again = () => sessions(view, open, choose, press)
    const list = el("sessions"), rows = [], put = (key, value, make) => rows.push([key, value, make])
    const threads = new Map(view.threads.map(t => [t.id, t]))
    const groups = (view.left || []).filter(line => line.own).map(line => line.group)
    let section = "new"
    const add = t => t && put(section + "/" + t.id, [{...t, then:t.since == null ? t.then : null}, view.owner, view.saved, absent(view), groups],
        () => session(t, view, open, groups, press))
    const mine = view.owner && !view.saved
    if (mine && view.left) {
        // What was begun and not sent. An empty one is nothing to come back to.
        view.threads.filter(t => t.new && t.line).forEach(add)
        if (view.left[0]?.thread) put("pinned", "", () => node("h2", "", "Pinned"))
        for (const line of view.left) {
            if (line.thread) add(threads.get(line.thread))
            else if (line.default || line.group) {
                const group = line.group ?? null
                section = line.default ? "default" : "group/" + group
                put(section, line, () => title(group ?? "Default", line, () => press("fold", {group})))
            } else {
                const folders = line.folders != null, count = line.folders ?? line.more
                const label = count ? count + " more" : "Show fewer"
                put(folders ? "folders" : "more", label, () => button(label, () => press("more", {folders}), "more"))
            }
        }
    } else view.threads.forEach(add)
    if (!rows.length) {
        const words = view.reach === "Here" ? "Nothing here yet. The plus begins a session." : "Nothing is saved here yet"
        put("empty", words, () => node("p", "quiet", words))
    }
    if (view.others.length) put("others", view.others, () => {
        const other = node("div")
        other.append(computers(view.others, choose))
        return other
    })
    const settled = mine ? view.settled.map(id => threads.get(id)).filter(Boolean) : []
    if (!settled.length) settledShown = 0
    else {
        section = "settled"
        const info = {open:settledShown > 0, end:settled.length}
        put(section, info, () => {
            const head = title("Settled", info, () => {
                settledShown = settledShown ? 0 : FEW
                again()
                if (settledShown) list.querySelector(".foot").nextSibling.scrollIntoView({block:"center", behavior:reduce.matches ? "instant" : "smooth"})
            })
            head.className = "foot"
            return head
        })
        settled.slice(0, settledShown).forEach(add)
        const left = Math.min(MORE, settled.length - settledShown), show = (label, count) => put(label, count, () => button(label, () => { settledShown = count; again() }, "more"))
        if (settledShown && left > 0) show("Show " + left + " more", settledShown + left)
        if (settledShown > FEW) show("Show less", FEW)
    }
    keep(list, rows)
    if (undo) {
        if (threads.get(undo.id)?.settled) receipt(list)
        else if (undo.timer || !threads.has(undo.id) || view.note) undo.remove()
    }
}
el("list").addEventListener("scroll", shut, {passive:true})
