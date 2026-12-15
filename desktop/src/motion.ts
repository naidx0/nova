// Looping motion runs as Web Animations, not CSS animations. React listens for animationiteration at the root, so
// Chromium wakes the main thread at the end of every CSS loop's iteration to fire it, and a dozen staggered dots woke
// it sixty times a second. A Web Animation fires no such event: its transform and opacity loop stays on the
// compositor, and a hidden window draws none of it.
//
// Low power motion steps each loop's whole iteration at 20 fps, one frame per 50ms with its keyframe curves kept, and
// puts every start and delay on one shared 50ms grid, so all the glyphs change on the same frames. A loop that steps
// itself (a reel's frames, the shimmer's 30 steps) keeps its own easing at both settings. Reduced motion runs no loop.
//
// Nothing caps how many loops run: every one is a transform or opacity loop on the compositor, so a sidebar full of
// working threads costs the main thread nothing.
export type Loop = {
  target: Element;
  keyframes: Keyframe[];
  duration: number;
  delay?: number;
  pseudoElement?: string;
  // The loop's own timing curve, such as steps(12) for a reel; low power keeps it.
  easing?: string;
  // Low power holds this loop still instead of stepping it.
  hold?: boolean;
};
type Live = Loop & { animation?: Animation };

const frame = 50;
const reduce = "(prefers-reduced-motion: reduce)";
const live = new Set<Live>();
let watching = false;
const grid = (ms: number) => Math.round(ms / frame) * frame;

function run(loop: Live) {
  const low = document.documentElement.dataset.motion === "low";
  if (matchMedia(reduce).matches || (low && loop.hold)) {
    loop.animation?.cancel();
    loop.animation = undefined;
    return;
  }
  const timing = {
    delay: low ? grid(loop.delay ?? 0) : (loop.delay ?? 0),
    easing: loop.easing ?? (low ? "steps(" + Math.round(loop.duration / frame) + ")" : "linear"),
  };
  if (loop.animation) loop.animation.effect?.updateTiming(timing);
  else
    loop.animation = loop.target.animate(loop.keyframes, {
      ...timing,
      duration: loop.duration,
      iterations: Infinity,
      pseudoElement: loop.pseudoElement,
    });
  // Starting on the grid also starts loops made together, such as the shimmer's window and copy, in step.
  loop.animation.startTime = grid(Number(loop.animation.startTime ?? document.timeline.currentTime));
}

// Start loops; the returned function stops them.
export function loop(loops: Loop[]) {
  const mine: Live[] = loops.map((l) => ({ ...l }));
  for (const l of mine) live.add(l), run(l);
  return () => {
    for (const l of mine) live.delete(l), l.animation?.cancel();
  };
}

export function setMotion(lowPower: boolean) {
  document.documentElement.dataset.motion = lowPower ? "low" : "full";
  for (const l of live) run(l);
  if (!watching) matchMedia(reduce).addEventListener("change", () => live.forEach(run));
  watching = true;
}

// A CSS time such as "2.4s" or "180ms", in milliseconds.
export const ms = (time: string) => parseFloat(time) * (/ms\s*$/.test(time) ? 1 : 1000);
