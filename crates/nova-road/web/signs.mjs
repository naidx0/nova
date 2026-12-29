// The signs of the window for who works, drawn the same way: window/src/signs/cells.rs. All of them keep one clock.
const CELLS = [[-.5, -1], [.5, -1], [-1, 0], [0, 0], [1, 0], [-.5, 1], [.5, 1]], ROUND = [0, 1, 5, null, 2, 4, 3]
const LIGHT = [1, .2, .3, .45, .62, .82], HALF = .158, NEXT = HALF * Math.sqrt(3) + .052
const soft = v => (v = Math.min(1, Math.max(0, v))) * v * (3 - 2 * v), out = v => 1 - (1 - v) ** 3, over = (v, all) => (v % all + all) % all

/** Six in a ring, for a list. Still: it waits. */
function ring(t, still) {
    const step = still ? 0 : Math.floor(t * 8)
    return LIGHT.map((_, i) => {
        const at = i * Math.PI / 3, light = LIGHT[over(i - step, 6)]
        return [.5 + .34 * Math.sin(at), .5 - .34 * Math.cos(at), .12, still && light < 1 ? .32 : light]
    })
}
/** Seven cells, for what is done this second: thinking turns, reading goes down, writing fills, running goes round. */
function cells(kind, t) {
    return CELLS.map(([a, b], i) => {
        let x = a * NEXT, y = b * NEXT * Math.sqrt(.75), half = HALF, light
        if (kind === "think") {
            const turned = soft(t / .9 % 1 * 1.7), way = Math.sin(turned * Math.PI), sin = Math.sin(turned * Math.PI / 3), cos = Math.cos(turned * Math.PI / 3);
            [x, y, light] = [(x * cos - y * sin) * (1 - .2 * way), (x * sin + y * cos) * (1 - .2 * way), i === 3 ? 1 : .5 + .3 * way]
        } else if (kind === "read") {
            const far = Math.abs(over(t * 3, 4) - b - 1.6)
            light = .26 + .74 * soft(1 - Math.min(far, Math.abs(far - 4)) * .8)
        } else if (kind === "write") {
            const come = over(t * 5, 10), full = Math.min(1, Math.max(0, come - i)), ends = come > 9 ? 10 - come : null
            half *= .72 + .28 * (ends ?? out(full))
            light = .24 + .76 * (ends ?? full)
        } else {
            const behind = i === 3 ? 3.6 : over(t * 8 - ROUND[i], 6)
            light = .26 + .74 * Math.max(1 - behind / 3.6, behind * 2 - 11, 0)
        }
        return [x + .5, y + .5, half, light]
    })
}
export function atwork(canvas, t, kind, size, ink) {
    const wide = Math.round(size * Math.min(3, devicePixelRatio || 1)), x = canvas.getContext("2d"), round = kind === "ring" || kind === "waits"
    if (canvas.width !== wide) {
        canvas.width = canvas.height = wide
        canvas.style.width = canvas.style.height = size + "px"
    }
    x.clearRect(0, 0, wide, wide)
    x.fillStyle = `rgb(${ink})`
    for (const [a, b, half, light] of round ? ring(t, kind === "waits") : cells(kind, t)) {
        x.globalAlpha = light
        x.beginPath()
        if (round) x.arc(a * wide, b * wide, half * wide, 0, 7)
        else for (let i = 0; i < 6; i++) x.lineTo((a + half * Math.sin(i * Math.PI / 3)) * wide, (b - half * Math.cos(i * Math.PI / 3)) * wide)
        x.fill()
    }
    x.globalAlpha = 1
}
