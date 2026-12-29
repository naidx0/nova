// The phone renders one frame and sends one press before the next redraw.
// Use the real Input queue. As in worker.mjs only the action reaches tab::act.
import {Input} from "../nova-road/web/input.mjs"

const frame = JSON.parse(process.argv[2])
const way = process.argv[3]
const input = new Input(({serial, ...action}) => {
    if (serial !== 1) throw Error("extra phone action")
    process.stdout.write(JSON.stringify(action))
})
input.show(frame, 0)
if (way === "send") {
    if (!input.text || !input.press("send")) throw Error("no message")
} else {
    const it = frame.also
    if (!it.ways.some(([id]) => id === way)) throw Error("no such offered choice")
    // The button in draw.mjs closes over the preview that was on screen.
    if (!input.press("draft", {thread:frame.current, draft:it.draft, rev:it.rev, with:way})) throw Error("no choice")
}
