import "./pages_v2.css";
import "./theme.css";
import { pasteImages } from "./images";

const shell = document.getElementById("first")!;
const width = Math.min(440, Math.max(232, Number(localStorage.getItem("sidebarWidth")) || 304));
shell.querySelector<HTMLElement>(".split")!.style.setProperty("--side", width + "px");
const box = shell.querySelector("textarea")!;
const send = shell.querySelector<HTMLButtonElement>(".send")!;
const events = new AbortController();
const options = { signal: events.signal };
const launch = {
  box, width, events, send: false, search: false,
  pastes: [] as Promise<PromiseSettledResult<File[]>>[],
  click: undefined as string | undefined,
};
export type Launch = typeof launch;

// A paste grants its native read only during the event. Keep the result, never replay the event.
box.addEventListener("paste", e => {
  launch.send = false;
  const data = e.clipboardData;
  if (!data) return;
  const result = pasteImages(data, window.nova.clipboardImage);
  if (Array.isArray(result) || !data.getData("text/plain")) e.preventDefault();
  launch.pastes.push(Promise.allSettled([result]).then(([paste]) => paste));
}, options);
box.addEventListener("input", () => {
  launch.send = false;
  send.disabled = !box.value.trim();
}, options);
window.addEventListener("keydown", e => {
  if (e.isComposing) return;
  if (e.target === box && e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    launch.send = !!box.value.trim() || !!launch.pastes.length;
  }
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    launch.search = true;
  }
  if (e.key === "Escape") launch.search = launch.send = false;
}, options);
shell.addEventListener("click", e => {
  const button = (e.target as Element).closest("button");
  if (button === send) launch.send = true;
  else if (button) launch.click = button.title || button.textContent;
}, options);

box.focus();
performance.mark("nova:interactive");
let started = false;
function start() {
  if (started) return;
  started = true;
  void import("./main").then(m => m.mount(launch));
}
for (const event of ["keydown", "pointerdown", "paste"])
  window.addEventListener(event, start, { ...options, capture: true });
requestAnimationFrame(() => requestAnimationFrame(start));
