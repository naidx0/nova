/* The other way: a dark edge and the light behind it. `sun`: Nova itself stands there. The paints are those of the member. */
const rise = (c, { wide, high, member, sun, x = .72, top = .62, r = 1.5, calm }) => {
  const dpr = devicePixelRatio || 1, g = c.getContext('2d'), p = MEMBERS[member].paints; c.width = wide * dpr; c.height = high * dpr; g.scale(dpr, dpr)
  const rgba = (h, a) => `rgba(${[1, 3, 5].map(i => parseInt(h.slice(i, i + 2), 16)).join()},${a})`
  g.fillStyle = '#0b0b0c'; g.fillRect(0, 0, wide, high)
  const R = Math.max(wide * .75, high * r), X = wide * x + R * .36, Y = high * top + Math.sqrt(R * R - (R * .36) ** 2), sx = wide * x, sy = high * top
  const glow = (cx, cy, rad, stops) => { const it = g.createRadialGradient(cx, cy, 0, cx, cy, rad); stops.forEach(([a, b]) => it.addColorStop(a, b)); g.fillStyle = it; g.fillRect(0, 0, wide, high) }
  // The air over the edge: a ring round the dark disc, strongest where the light stands.
  const ring = g.createRadialGradient(X, Y, R, X, Y, R + high * .75); [[0, .85], [.06, .5], [.2, .24], [.5, .08], [1, 0]].forEach(([a, b]) => ring.addColorStop(a, rgba(p[1], b)))
  g.fillStyle = ring; g.fillRect(0, 0, wide, high)
  const s = high * (sun ? .2 : .001)
  if (sun) { glow(sx, sy - s * .35, s * 5, [[0, rgba(p[3], .95)], [.19, rgba(p[2], .8)], [.26, rgba(p[1], .5)], [.5, rgba(p[1], .16)], [1, rgba(p[1], 0)]]); }
  // How far along the edge it reaches.
  const far = g.createRadialGradient(sx, sy, high * .2, sx, sy, wide * (sun ? .62 : .5)); far.addColorStop(0, 'rgba(11,11,12,0)'); far.addColorStop(1, 'rgba(11,11,12,1)'); g.fillStyle = far; g.fillRect(0, 0, wide, high)
  if (sun) { g.fillStyle = '#fffdf8'; g.beginPath(); g.arc(sx, sy - s * .35, s, 0, 7); g.fill() }
  g.fillStyle = '#0b0b0c'; g.beginPath(); g.arc(X, Y, R, 0, 7); g.fill()
  const line = g.createRadialGradient(sx, sy, 0, sx, sy, wide * .55); [[0, rgba(p[3], 1)], [.25, rgba(p[2], .9)], [.6, rgba(p[1], .5)], [1, rgba(p[1], 0)]].forEach(([a, b]) => line.addColorStop(a, b))
  g.strokeStyle = line; g.lineWidth = 1.6; g.shadowColor = p[1]; g.shadowBlur = 14; g.beginPath(); g.arc(X, Y, R, 0, 7); g.stroke(); g.stroke()
}
