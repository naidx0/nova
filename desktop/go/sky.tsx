// The threads as a small sky, in the brand's dither. The computer is the world in the middle. Each thread is a moon on a
// ring of its own kind: what needs the person hangs closest, lit violet; what works circles; what rests sits still and
// faint far out. A tap opens the nearest one. The list under it says the same in words.
import { useEffect, useRef } from "react";
import type { RowState } from "../src/row_state";
export type Moon = { id: string; title: string; state: RowState };
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
const CELL = 3;
const TALL = 58;
const look: Record<RowState, { ring: number; r: number; light: number; turn: number }> = {
  NeedsYou: { ring: 0.46, r: 6.5, light: 1, turn: 0.05 },
  Working: { ring: 0.7, r: 5, light: 1, turn: 0.32 },
  Waiting: { ring: 0.7, r: 5, light: 0.7, turn: 0.1 },
  Failed: { ring: 0.7, r: 4.5, light: 0.8, turn: 0 },
  Stopped: { ring: 1, r: 3, light: 0.5, turn: 0 },
  Done: { ring: 1, r: 4, light: 0.8, turn: 0 },
  Idle: { ring: 1, r: 2.6, light: 0.42, turn: 0 },
};
// A thread keeps its place in the sky whenever the list changes around it.
export function angleOf(id: string) {
  let h = 2166136261;
  for (const c of id) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  h = Math.imul(h ^ (h >>> 15), 2246822519);
  return ((h >>> 0) / 2 ** 32) * Math.PI * 2;
}
/** Where a moon is at `t` seconds, in cells from the sky's top left, `wide` cells across. */
export function placeOf(m: Moon, t: number, wide: number) {
  const { ring, turn } = look[m.state];
  const a = angleOf(m.id) + t * turn;
  return { x: wide / 2 + Math.cos(a) * ring * (wide / 2 - 9), y: TALL / 2 + Math.sin(a) * ring * (TALL / 2 - 6), front: Math.sin(a) > 0 };
}

export function Sky({ moons, online, open }: { moons: Moon[]; online: boolean; open: (id: string) => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const now = useRef({ moons, online });
  now.current = { moons, online };
  const redraw = useRef(() => {});
  const seconds = () => (matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : performance.now() / 1000);
  useEffect(() => {
    const el = canvas.current!;
    const g = el.getContext("2d")!;
    const scale = Math.min(3, Math.ceil(devicePixelRatio || 1));
    let wide = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    function draw() {
      clearTimeout(timer);
      const { moons, online } = now.current;
      const style = getComputedStyle(el);
      const ink = style.color;
      const violet = style.getPropertyValue("--plan");
      const t = seconds();
      g.clearRect(0, 0, el.width, el.height);
      const size = CELL * scale;
      const dot = (x: number, y: number) => g.fillRect(x * size, y * size, size - scale, size - scale);
      const ball = (cx: number, cy: number, r: number, light: number, turn: number) => {
        for (let y = Math.max(0, Math.floor(cy - r)); y <= Math.min(TALL - 1, cy + r); y++)
          for (let x = Math.max(0, Math.floor(cx - r)); x <= Math.min(wide - 1, cx + r); x++) {
            const dx = (x + 0.5 - cx) / r;
            const dy = (y + 0.5 - cy) / r;
            const d = dx * dx + dy * dy;
            if (d > 1) continue;
            // What is behind a body is hidden by it, lit or not.
            g.clearRect(x * size, y * size, size, size);
            const v = light * (0.12 + 0.95 * Math.max(0, dx * Math.cos(turn) * 0.7 - dy * 0.5 + Math.sqrt(1 - d) * 0.5));
            if (v * 16 > BAYER[(y % 4) * 4 + (x % 4)] + 0.5) dot(x, y);
          }
      };
      // The rings: a dot every few cells, so a moon's path reads before it moves.
      g.fillStyle = ink;
      g.globalAlpha = 0.22;
      for (const ring of [0.46, 0.7, 1])
        for (let i = 0, n = Math.round(110 * ring); i < n; i++) {
          const a = (i / n) * Math.PI * 2;
          dot(Math.round(wide / 2 + Math.cos(a) * ring * (wide / 2 - 9)), Math.round(TALL / 2 + Math.sin(a) * ring * (TALL / 2 - 6)));
        }
      g.globalAlpha = 1;
      const placed = moons.map((m) => ({ m, at: placeOf(m, t, wide) }));
      const paint = (front: boolean) => {
        for (const { m, at } of placed) {
          if (at.front !== front) continue;
          const { r, light } = look[m.state];
          const swell = m.state === "NeedsYou" ? 0.7 * Math.sin(t * 2.6) : 0;
          g.fillStyle = m.state === "NeedsYou" ? violet : ink;
          ball(at.x, at.y, r + swell, light, t * 0.6 + angleOf(m.id));
        }
      };
      paint(false);
      g.fillStyle = ink;
      ball(wide / 2, TALL / 2, 9.5, online ? 1 : 0.35, t * 0.3 + 0.6);
      paint(true);
      // Twelve frames a second is the dither's own pace, and only while something in it lives and is in view.
      const alive = moons.some((m) => m.state === "NeedsYou" || m.state === "Working" || m.state === "Waiting");
      if (alive && t && !document.hidden) timer = setTimeout(draw, 83);
    }
    redraw.current = draw;
    const fit = new ResizeObserver(() => {
      wide = Math.floor(el.clientWidth / CELL);
      el.width = wide * CELL * scale;
      el.height = TALL * CELL * scale;
      draw();
    });
    fit.observe(el);
    const theme = new MutationObserver(draw);
    theme.observe(document.documentElement, { attributeFilter: ["data-theme"] });
    document.addEventListener("visibilitychange", draw);
    return () => {
      clearTimeout(timer);
      fit.disconnect();
      theme.disconnect();
      document.removeEventListener("visibilitychange", draw);
    };
  }, []);
  useEffect(() => redraw.current(), [moons, online]);
  return (
    <canvas ref={canvas} className="sky" aria-hidden onClick={(e) => {
      const box = e.currentTarget.getBoundingClientRect();
      const x = (e.clientX - box.left) / CELL;
      const y = (e.clientY - box.top) / CELL;
      const t = seconds();
      const far = (m: Moon) => { const at = placeOf(m, t, box.width / CELL); return Math.hypot(at.x - x, at.y - y); };
      const near = moons.toSorted((a, b) => far(a) - far(b))[0];
      if (near && far(near) < 9) open(near.id);
    }} />
  );
}
