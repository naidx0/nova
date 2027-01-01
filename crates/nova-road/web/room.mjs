import {isCut} from "./again.mjs"

const el = id => document.getElementById(id)
const peopleButton = el("people")
const room = el("room")
const members = el("members")
const form = el("calling")
const name = el("myName")
const role = {owner:"Owner", read:"Can read", write:"Can read and write", ask:"Can write and ask the agent"}
let thread, me, was, last

function list() {
    name.value = ""
    was = undefined
    form.hidden = el("discard").hidden = true
    members.hidden = el("roomActions").hidden = false
}

export function closeRoom() {
    room.close()
    list()
}
room.onclose = () => { if (!room.open) list() }
el("closeRoom").onclick = () => {
    closeRoom()
    peopleButton.focus({preventScroll:true})
}
peopleButton.onclick = () => {
    room.style.top = peopleButton.getBoundingClientRect().bottom + 4 + "px"
    room.showModal()
}
el("cancelName").onclick = () => {
    list()
    el("rename").focus()
}
el("stay").onclick = () => {
    list()
    el("leaveRoom").focus()
}
el("rename").onclick = () => {
    was = name.value = me
    form.hidden = false
    members.hidden = el("roomActions").hidden = true
    name.oninput()
    name.focus()
    name.select()
}
name.oninput = () => {
    el("useName").disabled = !name.value.trim() || el("rename").disabled || me !== was
}

export function people(view, reach, press) {
    if (!view?.people && last === undefined) return
    if (thread !== view?.current || !view?.people) {
        if (room.open) closeRoom()
        thread = view?.current
        last = undefined
        if (!view?.people) {
            peopleButton.hidden = true
            peopleButton.ariaLabel = "People"
            members.replaceChildren()
            el("roomNote").textContent = ""
            me = undefined
            return
        }
    }
    // It connects, and nobody knows for how long: then the room can go from this phone alone, as when the computer is away.
    const {guest, unsent} = view, cut = isCut(reach) || !!view.trouble
    const key = JSON.stringify([view.people, guest, unsent, reach, cut, view.note])
    if (key === last) return
    last = key
    peopleButton.hidden = false
    peopleButton.ariaLabel = "Shared with " + view.people.filter(p => !p.me).map(p => p.name).join(", ")
    me = view.people.find(p => p.me)?.name
    members.replaceChildren(...view.people.map(person => {
        const line = document.createElement("p")
        const who = document.createElement("bdi")
        who.textContent = person.name
        const rights = document.createElement("small")
        rights.textContent = role[person.role]
        line.append(who, person.me ? " (You)" : "", rights)
        return line
    }))
    el("rename").disabled = !me || reach !== "Here"
    el("leaveRoom").hidden = !guest
    el("leaveRoom").disabled = el("go").disabled = reach === "Connecting" && !cut
    el("roomNote").textContent = guest && cut ? "Leave to remove this room from your phone." :
        reach !== "Here" ? "Waiting for the computer." :
        was && was !== me ? "Your name changed. Cancel and check it again." : view.note || ""
    const leave = discard => {
        if (press("leave", {thread, discard})) closeRoom()
    }
    el("go").onclick = () => leave(true)
    el("leaveRoom").onclick = () => {
        if (!unsent) return leave(false)
        members.hidden = el("roomActions").hidden = true
        el("discard").hidden = false
        el("stay").focus()
    }
    name.oninput()
    form.onsubmit = event => {
        event.preventDefault()
        if (!el("useName").disabled && press("name", {thread, was, name:name.value.trim()})) list()
    }
}
