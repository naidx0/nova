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
    const lane = i % 3 - 1;
    const progress = (i * .61803399) % 1;
    const spread = (i * .35355339) % 1 - .5;
    const fork = .5 - .5 * cos(PI * Math.min(1, Math.max(0, (progress - .12) / .72)));
    const curve = .5 - .5 * cos(PI * Math.min(1, progress * 1.8));
    const landing = .5 - .5 * cos(PI * Math.min(1, Math.max(0, (progress - .5) * 2)));
    samples.push({
      x: x1 * cos(rotation) - y1 * sin(rotation),
      y: x1 * sin(rotation) + y1 * cos(rotation),
      sx: ring * cos(angle), sy: y, sz: ring * sin(angle),
      tone: blade ? .58 : .94,
      lane, progress,
      branch: lane * .52 * fork + spread * (.08 + .16 * sin(PI * progress)),
      trace: -.51 + .58 * curve + (i % 2) * .39 * landing + spread * .048,
      fixed: i % 2 === 1,
    });
  }
  // Draw each trace in one color batch instead of switching ink for every point.
  return samples.sort((a, b) => Number(a.fixed) - Number(b.fixed));
}

const scenes = ['sphere', 'aperture', 'threads', 'replay'] as const;

function ease(x: number) {
  const t = Math.max(0, Math.min(1, x));
  return t * t * (3 - 2 * t);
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
    const root = canvas.closest<HTMLElement>('.desktop')!;
    const style = getComputedStyle(canvas);
    const color = style.getPropertyValue(mode === 'dark' ? '--paper' : '--ink');
    const accent = style.getPropertyValue(mode === 'dark' ? '--sky' : '--link');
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
      const stacked = canvas.clientWidth <= 800;
      const radius = min(width * (stacked ? .37 : .176), height * .38);
      const cx = width * (stacked ? .5 : .74);
      const clock = t / 4.6;
      const current = Math.floor(clock) % scenes.length;
      const mix = ease(((clock % 1) - .64) / .36);
      const weights = [0, 0, 0, 0];
      weights[current] = 1 - mix;
      weights[(current + 1) % scenes.length] = mix;
      const [sphere, mark, branches, replay] = weights;
      const feature = branches + replay;
      const scene = mix ? 'transition' : scenes[current];
      if (canvas.dataset.scene !== scene) canvas.dataset.scene = scene;
      const signal = String(Math.round(mark * 100) / 100);
      if (root.style.getPropertyValue('--signal') !== signal) root.style.setProperty('--signal', signal);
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
        const fade = (1 - .9 * feature) * min(1, 6 * u, 6 * (1 - u)) * min(1, .08 + Math.abs(width * u - cx) / radius);
        for (let j = -25; j <= 25; j++) {
          const v = j / 25;
          const bright = .5 + .5 * cos(v * 5 + a - t * .32);
          const side = (1 + bright) * unit;
          ctx.globalAlpha = (.09 + .39 * bright) * (1 - v * v) * fade;
          ctx.fillRect(round(width * u + dx * v), round(y + dy * v + 47 * unit * v * v * bend), side, side);
        }
      }

      const turn = .22 * t;
      const c = cos(turn), s = sin(turn);
      const size = max(1, radius / 103);
      const pulse = (t * .65) % 1;
      let blue = false;
      for (const p of dots) {
        const x = p.sx * c + p.sz * s;
        const z = p.sz * c - p.sx * s;
        const y = p.sy * .96 + z * .28;
        const depth = z * .96 - p.sy * .28;
        const light = max(0, -.45 * x - .68 * y + .55 * depth);
        const intensity = depth < 0 ? .095 : .18 + .8 * light;
        const glow = max(0, 1 - Math.abs(p.progress - pulse) * 7);
        const bx = p.progress * 1.35 - 1;
        const by = p.branch + sin(p.progress * 8 - t * 2 + p.lane) * sin(PI * p.progress) * .056;
        const rx = p.progress * 1.84 - .98;
        const scale = size * (1 + .28 * light * sphere - .25 * feature);
        ctx.globalAlpha = intensity * sphere + p.tone * mark + (.14 + .52 * glow) * branches + .16 * replay;
        if (replay && p.fixed && !blue) {
          ctx.fillStyle = accent;
          blue = true;
        }
        ctx.fillRect(round(cx + radius * (sphere * x + mark * p.x + branches * bx + replay * rx)),
          round(cy + radius * (sphere * y + mark * p.y + branches * by + replay * p.trace)), scale, scale);
      }
      if (!feature) return;

      // Anchor the labels to the same coordinates as the paths, including on phones.
      const label = (text: string, x: number, y: number, highlight = false) => {
        ctx.fillStyle = highlight ? accent : color;
        ctx.fillText(text, cx + radius * x, cy + radius * y);
      };
      const fontSize = max(radius * .086, width / canvas.clientWidth * 12);
      ctx.font = '500 ' + fontSize + 'px ' + style.getPropertyValue('--desktop');
      ctx.textBaseline = 'middle';
      ctx.globalAlpha = ease((branches - .75) * 4);
      if (branches) {
        label('Atlas', -1, -.16, true);
        ['Replay', 'Patch', 'Verify'].forEach((job, i) => {
          const y = (i - 1) * .52;
          ctx.fillStyle = accent;
          ctx.fillRect(cx + radius * .35, cy + radius * y - size * 1.7, size * 3.4, size * 3.4);
          label(job, .46, y);
        });
      }
      if (replay) {
        ctx.globalAlpha = ease((replay - .75) * 4);
        label('Flight 42', -.98, -.68);
        label('Hover / 40 cm', .15, -.06);
        label('Landed / 0 cm', .22, .63, true);
        const progress = ease((clock - Math.floor(clock)) / .54);
        const descent = -.51 + .29 * (1 - cos(PI * min(1, progress * 1.8)));
        const gap = .195 * (1 - cos(PI * max(0, (progress - .5) * 2)));
        for (const fixed of [false, true]) {
          ctx.beginPath();
          ctx.arc(cx + radius * (progress * 1.84 - .98), cy + radius * (descent + (fixed ? gap : 0)), size * 3.5, 0, 2 * PI);
          ctx.fillStyle = fixed ? accent : color;
          ctx.fill();
        }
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
