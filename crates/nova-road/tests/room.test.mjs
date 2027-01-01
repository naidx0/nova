import {test} from "node:test"
import assert from "node:assert/strict"

/** As much of a page as `room.mjs` touches. */
const node = () => ({
    style:{}, hidden:false, disabled:false, open:false, value:"", textContent:"", all:[],
    replaceChildren(...all) { this.all = all }, append(...all) { this.all.push(...all) },
    focus() {}, select() {}, close() { this.open = false }, showModal() { this.open = true },
})
const all = new Map()
const el = id => all.get(id) ?? all.set(id, node()).get(id)
globalThis.document = {getElementById:el, createElement:node}
const {people} = await import("../web/room.mjs")

test("a guest's room is drawn however the line stands, and one can leave it wherever nothing is on its way", () => {
    const view = {
        current:"room", guest:true, unsent:0, note:"",
        people:[{name:"Ada", role:"owner"}, {name:"Ben", role:"write", me:true}],
    }
    const pressed = []
    for (const [reach, note, busy] of [
        ["Here", "", false],
        ["Connecting", "Waiting for the computer.", true],
        ["Offline", "Leave to remove this room from your phone.", false],
        ["Away", "Leave to remove this room from your phone.", false],
    ]) {
        people(view, reach, (action, what) => pressed.push([reach, action, what.discard]))
        assert.equal(el("roomNote").textContent, note, reach)
        assert.equal(el("leaveRoom").hidden, false, reach)
        assert.equal(el("leaveRoom").disabled, busy, reach)
        assert.equal(el("members").all.length, 2, reach)
        el("leaveRoom").onclick()
    }
    assert.deepEqual(pressed.map(([reach]) => reach), ["Here", "Connecting", "Offline", "Away"])
    // A net that keeps the phone from the relay has no end that anybody knows.
    people({...view, trouble:"This phone can’t reach the relay."}, "Connecting", () => {})
    assert.deepEqual([el("roomNote").textContent, el("leaveRoom").disabled, el("go").disabled], ["Leave to remove this room from your phone.", false, false])
    people({...view, guest:false}, "Away", () => {})
    assert.equal(el("roomNote").textContent, "Waiting for the computer.", "one's own room is not left for a computer that is away")
})
