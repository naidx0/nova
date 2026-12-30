import {test} from "node:test"
import assert from "node:assert/strict"
import {Input} from "../web/input.mjs"

test("typing immediately after an answer keeps the next direction", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    const empty = {current:"one", draft:""}
    input.show(empty, 0)
    const choice = {ask:"question", index:1}
    assert.equal(input.press("choose", choice), true)
    assert.equal(input.press("choose", choice), false)
    input.edit("Follow")
    input.edit("Follow the river")
    assert.equal(input.press("steer"), true)
    assert.equal(input.press("steer"), false)
    assert.equal(input.show(empty, 0), "Follow the river")
    assert.equal(input.show(empty, 1), "Follow the river")
    assert.deepEqual(sent.map(command => command.action), ["choose", "edit"])
    assert.equal(sent[1].text, "Follow the river")
    input.show({current:"one", draft:sent[1].text}, 2)
    assert.deepEqual(sent[2], {serial:3, action:"steer", thread:"one", text:"Follow the river"})
    assert.equal(input.show(empty, 3), "")
    assert.ok(input.saved)
})
