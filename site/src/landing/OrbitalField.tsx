import { useEffect, useRef, useState } from 'react';

// Sample the same artwork as the header. The blades hold their orientation
// while a wave travels around the edge and briefly catches each one.
function wrapLogo(image: HTMLImageElement) {
  const mask = document.createElement('canvas');
  const side = 130;
  mask.width = mask.height = side;
  const ctx = mask.getContext('2d')!;
  ctx.drawImage(image, 0, 0, side, side);
  const pixels = ctx.getImageData(0, 0, side, side).data;
  const dots = [];
  for (let row = 0; row < side; row++) {
    for (let col = 0; col < side; col++) {
      const ink = pixels[(row * side + col) * 4 + 3] / 255;
      if (!ink) continue;
      const x = ((col + .5) / side - .5) * 1.9;
      const y = ((row + .5) / side - .5) * 1.9;
      dots.push({ x, y, angle: Math.atan2(y, x), ink });
    }
  }
  return dots;
}

export function OrbitalField({ moving, mode, footer = false }: { moving: boolean; mode: string; footer?: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const elapsed = useRef(0);
  const [dots, setDots] = useState<ReturnType<typeof wrapLogo>>([]);
  useEffect(() => {
    if (footer) return;
    const image = new Image();
    image.onload = () => setDots(wrapLogo(image));
    image.src = '/desktop/orbital-aperture.svg';
    return () => { image.onload = null; };
  }, [footer]);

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
      const unit = height / (footer ? 420 : 700);
      const stacked = canvas.clientWidth <= 800;
      const radius = min(width * (stacked ? .37 : .176), height * .38);
      const cx = width * (stacked ? .5 : .74);
      const cy = height * .49;
      ctx.clearRect(0, 0, width, height);
      ctx.fillStyle = color;

      if (footer) {
        ctx.font = (9 * unit) + 'px ' + style.getPropertyValue('--mono');
        const columns = Math.ceil(width / (8 * unit));
        for (let col = 0; col < columns; col++) {
          const u = col / columns;
          const a = u * PI * 2 - t * .18;
          for (let row = 0; row < 27; row++) {
            const v = row / 26;
            const crest = sin(a + v * 2.5) * .14 + cos(a * 2 - v + t * .24) * .09;
            const y = height * (.48 + crest + v * .68);
            const light = .5 + .5 * sin(a * 2 + v * 9 - .36 * t);
            ctx.globalAlpha = (.06 + .28 * light) * sin(v * PI) * (1 - u * .85);
            ctx.fillText(' .:+=#'[round(light * 5)], col * 8 * unit, y);
          }
        }
        return;
      }

      // A twisted ribbon of samples orbits the fixed aperture.
      const rows = 32;
      for (let i = 0; i < 390; i++) {
        const angle = i * (PI * 2 / 390) + t * .065;
        const wave = 3 * angle - .58 * t;
        const twist = 2 * angle + .33 * t;
        const dx = cos(angle), dy = sin(angle);
        const bend = .14 * cos(wave);
        for (let row = -rows; row <= rows; row += 2) {
          const v = row / rows;
          const r = 1.12 + bend + .26 * v * sin(twist) + .06 * v * v;
          const x = cx + radius * (r * dx - .15 * v * dy * cos(twist));
          const y = cy + radius * (r * dy + .15 * v * dx * cos(twist));
          const light = .5 + .5 * cos(wave - v * 3);
          const edge = min(1, (r - .88) * 6);
          const side = max(1, radius / 115) * (.7 + .52 * light);
          ctx.globalAlpha = max(0, edge) * (.1 + .62 * light) * (1 - v * v)
            * max(0, min(1, y / (unit * 55), (height - y) / (unit * 55)));
          ctx.fillRect(x, y, side, side);
        }
      }
      const size = max(1, radius / 85);
      for (const p of dots) {
        const pulse = .5 + .5 * cos(3 * p.angle - .58 * t);
        const side = size * (.96 + .13 * pulse);
        ctx.globalAlpha = p.ink * (.82 + .18 * pulse);
        ctx.fillRect(cx + radius * p.x - side / 2, cy + radius * p.y - side / 2, side, side);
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
  }, [moving, mode, dots, footer]);
  return <canvas className={footer ? "foot-field" : "aperture"} ref={ref} aria-hidden="true" />;
}
