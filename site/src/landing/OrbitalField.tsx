import { useEffect, useRef } from 'react';

// One quarter of orbital-aperture.svg, centered on the origin.
const blades = [
  [[-31.14, 0], [0, -31.14], [-15.63, -46]],
  [[0, -31.14], [15.63, -46], [23.12, -28.86]],
];

// A fixed correspondence keeps every dot on a continuous path between the two forms.
function points() {
  const samples = [];
  const { PI, cos, sin, sqrt } = Math;
  for (let i = 0; i < 11200; i++) {
    const y = (i + .5) / 5600 - 1;
    const ring = sqrt(1 - y * y);
    const angle = (i * 2.3999632297) % (2 * PI);
    const quarter = Math.floor(angle / (PI / 2));
    const blade = (i * .754877666) % 1 < .68 ? 0 : 1;
    const [a, b, c] = blades[blade];
    const u = sqrt((i * .56984029) % 1);
    const v = (i * .41421356) % 1;
    const [x1, y1] = a.map((n, j) => (n * (1 - u) + u * (b[j] * (1 - v) + c[j] * v)) / 50);
    const rotation = quarter * PI / 2;
    samples.push({
      x: x1 * cos(rotation) - y1 * sin(rotation),
      y: x1 * sin(rotation) + y1 * cos(rotation),
      sx: ring * cos(angle), sy: y, sz: ring * sin(angle),
      tone: blade ? .58 : .94,
    });
  }
  return samples;
}

export function OrbitalField({ moving, mode }: { moving: boolean; mode: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const elapsed = useRef(0);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const dots = points();
    const { sin, cos, PI, max, min, round } = Math;
    let frame = 0;
    let last = 0;
    let active = false;
    const color = getComputedStyle(canvas).color;
    function paint(time: number) {
      if (!ctx) return;
      if (active && moving) frame = requestAnimationFrame(paint);
      if (time && time - last < 32) return;
      if (time && last) elapsed.current += min(80, time - last) / 1000;
      last = time;
      const t = elapsed.current;
      const { width, height } = canvas;
      if (!height || !width) return;
      const unit = height / 700;
      const radius = min(width * (width < height * 1.2 ? .37 : .176), height * .38);
      const cx = width * (width < height * 1.2 ? .5 : .74);
      const cy = height * .49;
      ctx.clearRect(0, 0, width, height);
      ctx.fillStyle = color;

      // Let the ribbon pass behind the sphere and taper at both ends.
      const count = round(width / unit / 5);
      for (let i = 0; i < count; i++) {
        const u = i / count;
        const a = u * 2 * PI;
        const bend = sin(a * 1.25 + t * .32);
        const y = height * (.58 + .15 * cos(a * .9 - .13 * t) + .06 * bend);
        const twist = a * 1.32 + .145 * t;
        const dx = 63 * cos(twist) * unit;
        const dy = (106 + 63 * bend) * sin(twist) * unit;
        const fade = min(1, 6 * u, 6 * (1 - u)) * min(1, .08 + Math.abs(width * u - cx) / radius);
        for (let j = -25; j <= 25; j++) {
          const v = j / 25;
          const bright = .5 + .5 * cos(v * 5 + a - t * .32);
          const side = (1 + bright) * unit;
          ctx.globalAlpha = (.09 + .39 * bright) * (1 - v * v) * fade;
          ctx.fillRect(round(width * u + dx * v), round(y + dy * v + 47 * unit * v * v * bend), side, side);
        }
      }

      const wave = max(0, min(1, -.26 - 1.75 * cos(t * PI / 7)));
      const morph = wave * wave * (3 - 2 * wave);
      const turn = .22 * t;
      const c = cos(turn), s = sin(turn);
      const size = max(1, radius / 103);
      for (const p of dots) {
        const x = p.sx * c + p.sz * s;
        const z = p.sz * c - p.sx * s;
        const y = p.sy * .96 + z * .28;
        const depth = z * .96 - p.sy * .28;
        const light = max(0, -.45 * x - .68 * y + .55 * depth);
        const intensity = depth < 0 ? .095 : .18 + .8 * light;
        const scale = size * (1 + .28 * light * (1 - morph));
        ctx.globalAlpha = intensity + (p.tone - intensity) * morph;
        ctx.fillRect(round(cx + radius * (x + (p.x - x) * morph)),
          round(cy + radius * (y + (p.y - y) * morph)), scale, scale);
      }
    }
    function resize() {
      const scale = min(devicePixelRatio, 1.5);
      canvas.width = round(canvas.clientWidth * scale);
      canvas.height = round(canvas.clientHeight * scale);
      cancelAnimationFrame(frame);
      paint(0);
    }
    const size = new ResizeObserver(resize);
    const visibility = new IntersectionObserver(([entry]) => {
      active = entry.isIntersecting;
      cancelAnimationFrame(frame);
      if (active) paint(0);
    });
    size.observe(canvas);
    visibility.observe(canvas);
    return () => {
      size.disconnect();
      visibility.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [moving, mode]);
  return <canvas className="aperture" ref={ref} aria-hidden="true" />;
}
