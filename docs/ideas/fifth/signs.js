/* Small signs that something is at work, 13 to 64 px, one ink, nothing behind them: only the shape itself is drawn.
   atwork(canvas, seconds, {kind, size, ink})
     blocks   an agent works, wherever agents are listed: the logo with its opening, laid out in blocks; light spreads through it
     ring     work that happens now, in a talk: a ring of circles, light sinks through it. Also Nova's own */
const LOGO = ["..X.X..", ".XXXXX.", "XXX.XXX", ".X...X.", "XXX.XXX", ".XXXXX.", "..X.X.."]
const soften = v => v * v * (3 - 2 * v)
const SIGNS = {
  blocks(x, W, t) {
    const n = 7, step = Math.floor(W / n), gap = step < 3 ? 0 : Math.max(1, Math.round(step * .2)), off = Math.floor((W - n * step + gap) / 2)
    for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) {
      if (LOGO[j][i] !== "X") continue
      const v = soften(.5 + .5 * Math.cos(t * 3 - (i + j) * .42))
      x.globalAlpha = .26 + .74 * v
      x.beginPath()
      x.roundRect(off + i * step, off + j * step, step - gap, step - gap, step > 5 ? step * .16 : 0)
      x.fill()
    }
  },
  ring(x, W, t, size) {
    /* as many circles as fit without touching, each on the ring itself and not on a grid, so that it is round at every size */
    const n = size <= 20 ? 12 : size <= 36 ? 16 : 20, two = size > 36, R = W * (two ? .44 : .4)
    const put = (R, n, turn, r) => {
      for (let i = 0; i < n; i++) {
        const a = (i + turn) / n * Math.PI * 2, X = Math.cos(a) * R, Y = Math.sin(a) * R
        const v = soften(.5 + .5 * Math.cos(((Y / W + .5) / 1.15 - t * .5) * Math.PI * 2))
        x.globalAlpha = .22 + .78 * v
        x.beginPath()
        x.arc(W / 2 + X, W / 2 + Y, r * (.62 + .38 * v), 0, 7)
        x.fill()
      }
    }
    put(R, n, .5, W * (two ? .046 : size <= 20 ? .078 : .062))
    if (two) put(R * .76, n, 0, W * .04)
  },
}
function atwork(c, t, {kind = "blocks", size = 16, ink = [245, 245, 245]} = {}) {
  const D = Math.min(3, devicePixelRatio || 1), W = Math.round(size * D)
  if (c.width !== W) { c.width = c.height = W; c.style.width = c.style.height = size + "px" }
  const x = c.getContext("2d")
  x.globalAlpha = 1
  x.clearRect(0, 0, W, W)
  x.fillStyle = `rgb(${ink})`
  SIGNS[kind](x, W, t, size)
  x.globalAlpha = 1
}

/* The edge of the box: how full the talk's memory is, and the one light that says this session works.
   edge(canvas, seconds, {full, busy, wide})   full 0 to 100, busy 0 to 1 (it fades, so that a run ends softly)
   Used is one line, free is circles. The light runs along both: the line gets brighter where it passes, a circle swells.
   After the comet on the context line of Tern (MIT, Copyright (c) 2026 Stencil Labs, Inc.): one run in 2.2 s, quick at
   first and slower towards the end. */
const RUN = 2.4, glide = u => 1 - (1 - u) ** 2.2
function edge(c, t, {full, busy, wide}) {
  const D = Math.min(3, devicePixelRatio || 1), H = 8, W = Math.round(wide * D)
  if (c.width !== W) { c.width = W; c.height = H * D; c.style.width = wide + "px"; c.style.height = H + "px" }
  const x = c.getContext("2d"), end = wide * full / 100, bad = full >= 85, mid = H / 2
  x.setTransform(D, 0, 0, D, 0, 0)
  x.clearRect(0, 0, wide, H)
  const head = glide(t / RUN % 1) * (wide * 1.42) - wide * .04, tail = Math.max(70, wide * .24)
  const lit = X => { const d = head - X; return busy * (d < 0 ? soften(Math.max(0, 1 + d / 14)) : soften(Math.max(0, 1 - d / tail))) }
  const line = (from, to, ink) => { x.fillStyle = ink; x.beginPath(); x.roundRect(from, mid - .5, to - from, 1, .5); x.fill() }
  if (end > 1) {
    x.globalAlpha = 1
    line(0, end, bad ? "#ff6b6b" : "#8c8c8c")
    const g = x.createLinearGradient(head - tail, 0, head + 14, 0)
    g.addColorStop(0, "rgba(255,255,255,0)")
    g.addColorStop(tail / (tail + 14), "#fff")
    g.addColorStop(1, "rgba(255,255,255,0)")
    x.globalAlpha = busy
    line(Math.max(0, Math.min(end, head - tail)), Math.max(0, Math.min(end, head + 14)), g)
  }
  x.fillStyle = "#fff"
  for (let X = Math.ceil((end + 5) / 6) * 6; X <= wide - 1; X += 6) {
    const v = lit(X)
    x.globalAlpha = .26 + .74 * v
    x.beginPath()
    x.arc(X, mid, .7 + .75 * v, 0, 7)
    x.fill()
  }
  x.globalAlpha = 1
}
