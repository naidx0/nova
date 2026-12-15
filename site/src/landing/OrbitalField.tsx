import { useEffect, useRef } from 'react';

// Project a twisted ribbon of points. Rows bunch up into bright bands where the
// surface turns edge-on. Keep the logo separate, still and sharp at any scale.
export function OrbitalField({ moving, mode }: { moving: boolean; mode: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const phase = useRef(0);
  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const { sin, cos, PI } = Math;
    let frame = 0;
    let last = 0;
    let active = false;
    function paint(time: number) {
      if (!ctx) return;
      if (active && moving) frame = requestAnimationFrame(paint);
      if (time && time - last < 40) return;
      if (time && last) phase.current += Math.min(80, time - last) * .00032;
      last = time;
      const t = phase.current;
      const { width, height } = canvas;
      const unit = height / 700;
      ctx.clearRect(0, 0, width, height);
      ctx.fillStyle = getComputedStyle(canvas).color;
      const count = Math.round(width / unit / 4);
      for (let i = 0; i < count; i++) {
        const u = i / count;
        const a = u * 2 * PI;
        const bend = sin(a * 1.25 + t);
        const y = height * (.58 + .2 * cos(a * .9 - .39 * t) + .06 * bend);
        const twist = a * 1.32 + .45 * t;
        const dx = 63 * cos(twist) * unit;
        const dy = (130 + 74 * bend) * sin(twist) * unit;
        for (let j = -36; j <= 36; j++) {
          const v = j / 36;
          const bright = .5 + .5 * cos(v * 5 + a - t);
          const side = (.95 + 1.45 * bright) * unit;
          ctx.globalAlpha = (.13 + .53 * bright) * (1 - v * v);
          ctx.fillRect(Math.round(width * u + dx * v), Math.round(y + dy * v + 47 * unit * v * v * bend), side, side);
        }
      }
    }
    function resize() {
      const scale = Math.min(devicePixelRatio, 1.5);
      canvas.width = Math.round(canvas.clientWidth * scale);
      canvas.height = Math.round(canvas.clientHeight * scale);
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
  return <canvas ref={ref} aria-hidden="true" />;
}
