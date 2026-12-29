import {test} from "node:test"
import assert from "node:assert/strict"
import {Sentence, replies} from "../web/input.mjs"

test("a slow write leaves only the latest routine draft to save, including a final deletion", () => {
    const sent = []
    const sentence = new Sentence(text => sent.push(text))
    assert.ok(sentence.saved)
    for (let n = 1; n <= 10_000; n++) sentence.edit(String(n))
    assert.deepEqual(sent, ["1"])
    assert.equal(sentence.saved, false)
    sentence.confirm()
    assert.deepEqual(sent, ["1", "10000"])
    sentence.edit("Almost")
    sentence.edit("")
    sentence.confirm()
    assert.deepEqual(sent, ["1", "10000", ""])
    assert.equal(sentence.saved, false)
    sentence.confirm()
    assert.ok(sentence.saved)
    assert.throws(() => sentence.confirm())
})

test("own words stay with the question they were written for, until they are sent", () => {
    const kept = []
    replies.keep = text => kept.push(text)
    replies.write("asks 1 How many days?", "Fourteen")
    replies.write("asks 1 And at Christmas?", "Thirty")
    assert.equal(replies.all["asks 1 How many days?"], "Fourteen")
    replies.sent("Thirty")
    assert.deepEqual(JSON.parse(kept.at(-1)), {"asks 1 How many days?":"Fourteen"})
    replies.sent("Thirty")
    assert.equal(kept.length, 3, "nothing was there to forget")
    replies.sent("Fourteen")
    assert.equal(kept.at(-1), "", "nothing is left in the store")
    for (let n = 0; n < 12; n++) replies.write("asks " + n, "words " + n)
    assert.deepEqual(Object.values(replies.all), [4, 5, 6, 7, 8, 9, 10, 11].map(n => "words " + n))
})
