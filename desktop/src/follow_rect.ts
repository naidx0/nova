// A native view (the Browser's page) is placed in window coordinates, so it has to follow its slot when the slot moves
// without changing size: a ResizeObserver never sees that (the chat column dragged, a panel opening beside it) and the
// page was left floating over the chat. Checked once a frame while the page is shown: one rect read, and `onMove` only
// when the whole pixel position or size differs from what it last said.
const key = (b: DOMRect) => [b.x, b.y].map(Math.round).concat([b.width, b.height].map(Math.floor)).join(",");

export function followRect(slot: () => Element | null, onMove: () => void) {
  let last = slot() ? key(slot()!.getBoundingClientRect()) : "";
  let frame = 0;
  const tick = () => {
    frame = requestAnimationFrame(tick);
    const el = slot();
    if (!el) return;
    const now = key(el.getBoundingClientRect());
    if (now === last) return;
    last = now;
    onMove();
  };
  frame = requestAnimationFrame(tick);
  return () => cancelAnimationFrame(frame);
}
