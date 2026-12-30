// MEASURING ONLY. The real engine and desk of the phone over made-up data, in the place of the network.
import init, {Bench} from "./pkg/nova_road.js"
const line = new BroadcastChannel("bench")
let b, fast = false, kinds = new Set(), waiting = false, changed = true, wake = 0, first = true, log = [], began
// Chromium slows no worker. So after each piece of work this one waits, at full load, for as long as an old phone would still
// work: `slow` is how much longer a fixed piece of work takes in the slowed page than here.
let slow = 1, busy = 0, upto = 0
const slowly = does => {
    const t = performance.now(), out = does(), took = performance.now() - t, until = t + took * slow
    while (performance.now() < until);
    busy += performance.now() - t
    return out
}
const at = () => performance.timeOrigin + performance.now()
function show() {
    if (waiting || !changed) return
    waiting = true; changed = false
    const t0 = performance.now(), quick = fast && !first && kinds.size && !kinds.has("all")
    // The ceiling: only what changed is made. Else what the phone does today.
    const all = slowly(() => quick ? [...kinds].map(it => b.quick(it === "grow" ? 1 : 2)) : [b.turn()])
    kinds.clear()
    const json = all.join(""), t1 = performance.now(), parsed = slowly(() => all.map(it => JSON.parse(it))), t2 = performance.now()
    const picture = parsed[0]
    parsed.slice(1).forEach(it => Object.assign(picture.view, it.view))
    picture.view.others = []
    picture.awake = wake
    picture.ack = ack
    if (first) picture.words = {}
    first = false
    picture.upto = upto
    slowly(() => postMessage(picture))
    log.push({turn:t1 - t0, parse:t2 - t1, post:performance.now() - t2, bytes:json.length})
}
let ack = 0
const queue = []
self.onmessage = async ({data}) => {
    if (!b) {
        const cfg = await (await fetch("/bench.json")).json()
        const t0 = performance.now()
        await init()
        const t1 = performance.now()
        b = new Bench(cfg.sessions, cfg.talk, cfg.answer)
        fast = cfg.fast
        line.postMessage({ready:true, init:t1 - t0, make:performance.now() - t1})
        return show()
    }
    if (data === null) { waiting = false; line.postMessage({drawn:true}); return show() }
    if (data.attention) { kinds.add("all"); wake = data.attention.wake; changed = true; return show() }
    if (data.keep || data.small) return
    const {serial, ...action} = data
    ack = serial
    const t = performance.now()
    kinds.add("all")
    slowly(() => b.act(serial, JSON.stringify(action)))
    log.push({act:performance.now() - t, action:action.action})
    changed = true
    show()
}
line.onmessage = ({data}) => {
    if (data.slow) { slow = data.slow; busy = 0; return }
    if (data.log) { line.postMessage({log, busy}); log = []; return }
    if (data.spin) { const t = performance.now(); let x = 0; for (let i = 0; i < 2e7; i++) x += i % 7; return line.postMessage({spun:performance.now() - t, x}) }
    if (data.memory) return line.postMessage({wasm:b.memory?.()})
    if (data.bye) { const t = performance.now(); const n = b.bye(); line.postMessage({bye:performance.now() - t, bytes:n}); return }
    const t = performance.now()
    if (data.grow) { upto++; slowly(() => b.grow(data.grow)); kinds.add("grow") }
    if (data.step) { slowly(() => b.step()); kinds.add("step") }
    log.push({hear:performance.now() - t})
    changed = true
    show()
}
