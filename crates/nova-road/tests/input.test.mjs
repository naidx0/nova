import {test} from "node:test"
import assert from "node:assert/strict"
import {Input, ways} from "../web/input.mjs"

test("older replies do not overwrite characters typed while a save is pending", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    input.show({current:"one", draft:""}, 0)
    input.edit("a")
    input.edit("ab")
    input.edit("abc")
    assert.equal(input.show({current:"one", draft:""}, 0), "abc")
    assert.equal(input.saved, false)
    assert.equal(sent.length, 1)
    assert.equal(input.show({current:"one", draft:"a"}, 1), "abc")
    assert.deepEqual(sent[1], {serial:2, action:"edit", thread:"one", text:"abc", was:"a"})
    assert.equal(input.saved, false)
    assert.equal(input.show({current:"one", draft:"abc"}, 2), "abc")
    assert.equal(input.saved, true)
})

test("a queued draft choice follows only the edits visible at the press", () => {
    for (const way of ["take", "both", "leave"]) {
        for (const [draft, rev, expected] of [
            ["mine", "7:b", "7:b"], ["changed", "7:a", null], ["mine", "8:b", null]
        ]) {
            const sent = []
            const input = new Input(command => sent.push(command))
            input.show({current:"one", draft:"m"}, 0)
            input.edit("mi")
            input.edit("mine")
            const choice = {thread:"one", draft:"other", rev:"7:a", with:way}
            assert.ok(input.press("draft", choice))
            input.show({current:"one", draft:"mi"}, 1)
            assert.equal(sent[1].text, "mine")
            input.show({current:"one", draft, also:{draft:"other", rev}}, 2)
            if (expected) assert.deepEqual(sent[2], {action:"draft", serial:3, ...choice, rev:expected})
            else assert.equal(sent.length, 2)
        }
    }
})

test("a send waits for the last edit and cannot be pressed twice", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    input.show({current:"one", draft:""}, 0)
    input.edit("one")
    input.edit("the whole message")
    assert.ok(input.press("send"))
    assert.ok(input.locked)
    assert.equal(input.press("send"), false)
    assert.equal(input.press("open", {thread:"two"}), false)
    assert.equal(input.show({current:"one", draft:"one"}, 1), "the whole message")
    assert.equal(sent.length, 2)
    assert.equal(sent[1].text, "the whole message")
    assert.equal(input.show({current:"one", draft:"the whole message"}, 2), "the whole message")
    assert.deepEqual(sent[2], {serial:3, action:"send", thread:"one", text:"the whole message"})
    assert.equal(input.show({current:"one", draft:""}, 3), "")
    assert.equal(input.locked, false)
    assert.ok(input.saved)
    assert.ok(input.press("open", {thread:"two"}))
    assert.equal(input.show({current:"two", draft:"another draft"}, 4), "another draft")
})

for (const action of ["edit", "choose", "picks"]) for (const current of ["two", null]) {
    test(`losing a thread during ${action} leaves ${current ?? "the list"} usable`, () => {
        const sent = []
        const input = new Input(command => sent.push(command))
        const old = {current:"one", draft:""}
        input.show(old, 0)
        if (action === "edit") input.edit("hello")
        else assert.ok(input.press(action, {ask:"when", ...action === "choose" ? {index:0} : {picks:[0, 1]}}))
        const view = {current, draft:current ? "another draft" : ""}
        assert.equal(input.show(view, 0), action === "edit" ? "hello" : "")
        assert.equal(input.thread, "one")
        assert.equal(input.saved, false)
        assert.equal(input.show(view, 1), view.draft)
        assert.equal(input.thread, current)
        assert.equal(input.base, view.draft)
        assert.ok(input.saved && !input.answering && !input.locked)
        assert.equal(input.show(old, 0), view.draft)
        assert.equal(sent.length, 1)
        if (!current) {
            input.edit("nowhere")
            assert.ok(input.press("open", {thread:"two"}))
            input.show({current:"two", draft:"another draft"}, 2)
        }
        input.edit("next")
        assert.deepEqual(sent.at(-1), {action:"edit", serial:current ? 2 : 3, thread:"two", was:"another draft", text:"next"})
        assert.throws(() => input.show(old, sent.length + 1))
        assert.equal(input.show({current:"two", draft:"next"}, sent.length), "next")
        assert.ok(input.saved)
    })
}

test("a pending send cannot move to another thread", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    input.show({current:"one", draft:""}, 0)
    input.edit("keep me")
    input.press("steer")
    // A deleted thread has a valid acknowledgement. Keep its words apart from the live box.
    const kept = []
    assert.equal(input.show({current:"two", draft:"unrelated"}, 1, draft => kept.push(draft)), "unrelated")
    assert.equal(sent.length, 1)
    assert.deepEqual(kept, [{thread:"one", text:"keep me"}])
    assert.equal(input.text, "unrelated")
    assert.ok(input.saved && !input.locked)
})

test("only the last words survive a deletion, never a queued press for the old question", () => {
    for (const action of ["edit", "choose", "picks"]) {
        const sent = [], kept = []
        const input = new Input(command => sent.push(command))
        input.show({current:"one", draft:""}, 0)
        if (action !== "edit") input.press(action, {ask:"why"})
        input.edit("first")
        input.edit("last\n雨")
        assert.ok(input.press(action === "edit" ? "choose" : "send", {ask:"why"}))
        for (const ack of [0, 1, 1]) input.show({current:null, draft:""}, ack, draft => kept.push(draft))
        assert.deepEqual(kept, [{thread:"one", text:"last\n雨"}])
        assert.equal(sent.length, 1)
        assert.ok(input.saved && !input.locked && !input.answering)
        assert.ok(input.press("new"))
        assert.deepEqual(sent[1], {action:"new", serial:2})
    }
})

test("a long paste burst takes bounded space and the latest text survives", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    input.show({current:"one", draft:""}, 0)
    for (let i=0; i<10000; i++) input.edit(String(i))
    assert.equal(sent.length, 1)
    input.show({current:"one", draft:"0"}, 1)
    assert.equal(sent.length, 2)
    assert.equal(sent[1].text, "9999")
    assert.equal(input.show({current:"one", draft:"9999"}, 2), "9999")
    assert.equal(input.saved, true)
})

test("a card names the question on the screen, even while a different draft saves", () => {
    const sent = []
    const input = new Input(message => sent.push(message))
    input.show({current:"first", draft:""}, 0)
    input.edit("Keep this")
    const reply = {thread:"second", ask:"when", index:1}
    assert.ok(input.press("answer", reply))
    assert.equal(input.press("answer", reply), false)
    input.show({current:"first", draft:"Keep this"}, 1)
    assert.deepEqual(sent[1], {serial:2, action:"answer", ...reply})
    assert.equal(input.press("choose", {ask:"other", index:0}), false)
    assert.equal(input.show({current:"first", draft:"Keep this"}, 2), "Keep this")
    assert.ok(input.saved)
    const choice = {decision:"branch", revision:"9007199254740993", index:0}
    assert.ok(input.press("decide", choice))
    assert.deepEqual(sent[2], {serial:3, action:"decide", ...choice})
    assert.equal(input.press("decide", choice), false)
    assert.equal(input.show({current:"first", draft:"Keep this"}, 3), "Keep this")
    assert.equal(sent.length, 3)
})

test("a scanned link supplies only the invitation, never the digits", async () => {
    const {invitation} = await import("../web/input.mjs")
    const hash = "#" + "a".repeat(64) + "." + "f".repeat(32)
    assert.equal(invitation(hash), "nova://join/" + hash)
    for (const other of ["", "#one", hash + "0", hash + "\n", hash + "?code=" + "0".repeat(6),
        "https://localhost/" + hash, hash.replace(".", "/"), hash.replace("a", "z")]) {
        assert.equal(invitation(other), "")
    }
})

test("an Inbox change follows the draft and never borrows its thread", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    const view = {current:"this", draft:"Message"}
    input.show({...view, draft:""}, 0)
    input.edit(view.draft)
    const text = "Every hour check the tide"
    assert.ok(input.press("routine", {text}))
    assert.equal(input.press("routine", {text}), false)
    assert.equal(input.show(view, 1), view.draft)
    assert.deepEqual(sent[1], {serial:2, action:"routine", text})
    input.show(view, 2)
    const change = {routine:"tide", revision:"9007199254740993", paused:true}
    assert.ok(input.press("pause", change))
    assert.deepEqual(sent[2], {serial:3, action:"pause", ...change})
    assert.equal(input.show(view, 3), view.draft)
})

test("words from another device come into the box, but never over what is being typed", () => {
    const sent = []
    const input = new Input(command => sent.push(command))
    input.show({current:"one", draft:""}, 0)
    assert.equal(input.show({current:"one", draft:"Half a"}, 0), "Half a")
    input.edit("Half a loaf")
    assert.deepEqual(sent[0], {serial:1, action:"edit", thread:"one", text:"Half a loaf", was:"Half a"})
    // Saved, and in the same moment somebody went on with it at the desk.
    assert.equal(input.show({current:"one", draft:"Half a loaf of bread"}, 1), "Half a loaf of bread")
    assert.ok(input.saved)
    input.edit("Half a loaf of bread, please")
    input.edit("Half a loaf of bread, please.")
    // The same, but more was typed here meanwhile: the desk hears what that was typed into and keeps both.
    assert.equal(input.show({current:"one", draft:"Nothing"}, 2), "Half a loaf of bread, please.")
    assert.equal(sent[2].was, "Half a loaf of bread, please")
})

test("words go into the work with the round button, and wait only with the one beside it", () => {
    assert.deepEqual(ways(true, undefined), {send:"steer", later:"send"})
    // An answer is no word into the work, and where nobody works there is nothing to wait for.
    assert.deepEqual(ways(true, {id:1}), {send:"send"})
    assert.deepEqual(ways(false, undefined), {send:"send"})
})
