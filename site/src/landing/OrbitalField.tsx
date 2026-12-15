import { useEffect, useRef, useState } from 'react';

// A Fibonacci lattice keeps the background stipple even at the poles.
const samples = 6800;
const surface = Array.from({ length: samples }, (_, i) => {
  const y = (i + .5) * 2 / samples - 1;
  const ring = Math.sqrt(1 - y * y);
  const angle = i * Math.PI * (3 - Math.sqrt(5));
  return { x: ring * Math.cos(angle), y, z: ring * Math.sin(angle), ink: 0 };
});

// Project the header artwork onto the front hemisphere. Each sample stays
// attached to that point on the globe throughout the rotation.
function wrapLogo(image: HTMLImageElement) {
  const mask = document.createElement('canvas');
  const side = 130;
  mask.width = mask.height = side;
  const ctx = mask.getContext('2d')!;
  ctx.drawImage(image, 0, 0, side, side);
  const pixels = ctx.getImageData(0, 0, side, side).data;
  const dots = surface.slice();
  for (let row = 0; row < side; row++) {
    for (let col = 0; col < side; col++) {
      const ink = pixels[(row * side + col) * 4 + 3] / 255;
      if (!ink) continue;
      const x = ((col + .5) / side - .5) * 1.9;
      const y = ((row + .5) / side - .5) * 1.9;
      dots.push({ x, y, z: Math.sqrt(1 - x * x - y * y), ink });
    }
  }
  return dots;
}

export function OrbitalField({ moving, mode }: { moving: boolean; mode: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const elapsed = useRef(0);
  const [dots, setDots] = useState(surface);
  useEffect(() => {
    const image = new Image();
    image.onload = () => setDots(wrapLogo(image));
    image.src = '/desktop/orbital-aperture.svg';
    return () => { image.onload = null; };
  }, []);

  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const { sin, cos, PI, max, min, round } = Math;
    let frame = 0;
    let last = 0;
    let active = false;
    const style = getComputedStyle(canvas);
    const color = style.getPropertyValue(mode === 'dark' ? '--paper' : '--ink');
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
        const fade = min(1, 6 * u, 6 * (1 - u)) * min(1, .04 + Math.abs(width * u - cx) / radius);
        for (let j = -25; j <= 25; j++) {
          const v = j / 25;
          const bright = .5 + .5 * cos(v * 5 + a - t * .32);
          const side = (1 + bright) * unit;
          ctx.globalAlpha = (.09 + .39 * bright) * (1 - v * v) * fade;
          ctx.fillRect(round(width * u + dx * v), round(y + dy * v + 47 * unit * v * v * bend), side, side);
        }
      }

      // A slightly tilted spin axis keeps the mark readable as it rolls
      // over the surface. Both layers share the same rigid rotation.
      const turn = t * PI / 14;
      const c = cos(turn), s = sin(turn);
      const tilt = .16;
      const a = cos(tilt), b = sin(tilt);
      const size = max(1, radius / 104);
      for (const p of dots) {
        const localX = a * p.x - b * p.z;
        const localZ = b * p.x + a * p.z;
        const spunX = localX * c - p.y * s;
        const x = a * spunX + b * localZ;
        const y = localX * s + p.y * c;
        const depth = a * localZ - b * spunX;
        if (depth <= 0) continue;
        const light = max(0, -.45 * x - .68 * y + .55 * depth);
        const rim = (1 - depth) ** 3;
        const scale = size * (p.ink ? 1.21 : .86 + .2 * light);
        ctx.globalAlpha = p.ink
          ? p.ink * (.84 + .16 * light)
          : .12 + .33 * light + .19 * rim;
        ctx.fillRect(cx + radius * x - scale / 2, cy + radius * y - scale / 2, scale, scale);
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
  }, [moving, mode, dots]);
  return <canvas className="aperture" ref={ref} aria-hidden="true" />;
}
