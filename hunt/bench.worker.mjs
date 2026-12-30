// MEASURING ONLY. The real engine and desk of the phone over made-up data, in the place of the network.
import init, {Bench} from "./pkg/nova_road.js"
const line = new BroadcastChannel("bench")
let b, waiting = false, changed = true, wake = 0, first = true, log = [], began
const at = () => performance.timeOrigin + performance.now()
function show() {
    if (waiting || !changed) return
    waiting = true; changed = false
    const t0 = performance.now(), json = b.turn(), t1 = performance.now(), picture = JSON.parse(json), t2 = performance.now()
    picture.view.others = []
    picture.awake = wake
    picture.ack = ack
    if (first) picture.words = {}
    first = false
    postMessage(picture)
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
        line.postMessage({ready:true, init:t1 - t0, make:performance.now() - t1})
        return show()
    }
    if (data === null) { waiting = false; line.postMessage({drawn:true}); return show() }
    if (data.attention) { wake = data.attention.wake; changed = true; return show() }
    if (data.keep || data.small) return
    const {serial, ...action} = data
    ack = serial
    const t = performance.now()
    b.act(serial, JSON.stringify(action))
    log.push({act:performance.now() - t, action:action.action})
    changed = true
    show()
}
line.onmessage = ({data}) => {
    if (data.log) { line.postMessage({log}); log = []; return }
    if (data.spin) { const t = performance.now(); let x = 0; for (let i = 0; i < 2e7; i++) x += i % 7; return line.postMessage({spun:performance.now() - t, x}) }
    if (data.memory) return line.postMessage({wasm:b.memory?.()})
    if (data.bye) { const t = performance.now(); const n = b.bye(); line.postMessage({bye:performance.now() - t, bytes:n}); return }
    const t = performance.now()
    if (data.grow) b.grow(data.grow)
    if (data.step) b.step()
    log.push({hear:performance.now() - t})
    changed = true
    show()
}
