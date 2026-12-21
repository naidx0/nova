// Two worlds and the light between them: this device and the computer, drawn in the brand's dither. Pixels cross from
// one to the other while they look for each other, and the gap closes to one once they are linked.
import { useEffect, useRef } from "react";
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const CELL = 3;
const W = 96;
const H = 56;

export function Orb({ linked = false }: { linked?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const goal = useRef(linked);
  goal.current = linked;
  useEffect(() => {
    const el = canvas.current!;
    const g = el.getContext("2d")!;
    const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const scale = Math.min(3, Math.ceil(devicePixelRatio || 1));
    el.width = W * CELL * scale;
    el.height = H * CELL * scale;
    let near = goal.current ? 1 : 0;
    let frame = 0;
    let last = 0;
    function draw(ms: number) {
      frame = still ? 0 : requestAnimationFrame(draw);
      if (ms - last < 80 && last) return;
      last = ms || 1;
      near += ((goal.current ? 1 : 0) - near) * 0.18;
      const t = still ? 2 : ms / 1000;
      const ink = getComputedStyle(el).color;
      g.clearRect(0, 0, el.width, el.height);
      g.fillStyle = ink;
      const gap = 27 - 15 * near;
      const worlds = [{ x: W / 2 - gap, r: 11, turn: t * 0.5 }, { x: W / 2 + gap, r: 17, turn: t * 0.35 + 2 }];
      for (let y = 0; y < H; y++)
        for (let x = 0; x < W; x++) {
          let v = 0;
          for (const o of worlds) {
            const dx = (x + 0.5 - o.x) / o.r;
            const dy = (y + 0.5 - H / 2) / o.r;
            const d = dx * dx + dy * dy;
            if (d > 1) continue;
            const z = Math.sqrt(1 - d);
            v = Math.max(v, 0.08 + 0.95 * Math.max(0, dx * Math.cos(o.turn) * 0.7 - dy * 0.45 + z * (0.35 + 0.3 * Math.sin(o.turn))));
          }
          if (!v && Math.abs(y + 0.5 - H / 2) < 2.5) {
            const from = worlds[0].x + worlds[0].r;
            const along = (x - from) / Math.max(1, worlds[1].x - worlds[1].r - from);
            if (along > 0 && along < 1) v = Math.max(0, Math.sin((along * 3 - t * 1.4) * Math.PI * 2)) * 0.8;
          }
          if (v * 16 > BAYER[(y % 4) * 4 + (x % 4)] + 0.5)
            g.fillRect(x * CELL * scale, y * CELL * scale, (CELL - 1) * scale, (CELL - 1) * scale);
        }
    }
    draw(0);
    return () => cancelAnimationFrame(frame);
  }, []);
  return <canvas ref={canvas} className="orb" style={{ width: W * CELL, height: H * CELL }} aria-hidden />;
}
