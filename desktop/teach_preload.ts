import { ipcRenderer } from "electron";
import { REDACTED, redactText, safeTeachUrl, sensitiveField, type TeachStep } from "./src/teach_trace";

type Field = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement | HTMLElement;
const textInput = /^(?:text|search|email|tel|url|number|password|date|datetime-local|time|month|week|color|range)$/;
const commandKey = /^(?:Enter|Tab|Escape|Backspace|Delete|Arrow(?:Up|Down|Left|Right)|Home|End|Page(?:Up|Down)|F(?:[1-9]|1[0-2]))$/;

// Use DOM structure only. IDs, labels, titles and custom element names can contain page secrets.
function selector(element: Element): string | undefined {
  const path: string[] = [];
  for (let node: Element | null = element; node && node !== document.body; node = node.parentElement) {
    if (!node.parentElement || path.length >= 64) return;
    path.unshift(":nth-child(" + (Array.prototype.indexOf.call(node.parentElement.children, node) + 1) + ")");
  }
  return ["body", ...path].join(" > ");
}

function fieldOf(element: EventTarget | null): Field | undefined {
  if (element instanceof HTMLInputElement) return textInput.test(element.type) ? element : undefined;
  if (element instanceof HTMLTextAreaElement || element instanceof HTMLSelectElement) return element;
  if (element instanceof HTMLElement && element.isContentEditable) return element.closest<HTMLElement>("[contenteditable]") ?? element;
}

function isSensitive(element: Field): boolean {
  const attrs = ["type", "name", "id", "autocomplete", "aria-label", "placeholder", "title"];
  const refs = element.getAttribute("aria-labelledby")?.split(/\s+/) ?? [];
  const labels = "labels" in element ? Array.from(element.labels ?? [], (label) => label.textContent) : [];
  const hint = [...attrs.map((attr) => element.getAttribute(attr)), ...labels,
    ...refs.map((id) => document.getElementById(id)?.textContent)].join(" ");
  return sensitiveField.test(hint) || (element instanceof HTMLInputElement && element.type === "password");
}

if (window === window.top && /^(?:http|https):$/.test(location.protocol)) {
  const dirty = new Map<Field, { target: string; value: string }>();
  let id: string | undefined;

  function send(step: TeachStep) {
    if (id) ipcRenderer.send("teach.step", id, step);
  }
  function navigate() {
    const url = safeTeachUrl(location.href);
    if (url) send({ kind: "navigate", url });
  }
  function flush(element?: Field) {
    for (const [input, { target, value: snapshot }] of dirty) {
      if (element && element !== input) continue;
      dirty.delete(input);
      const value = !input.isConnected || isSensitive(input) ? REDACTED : snapshot;
      send({ kind: "fill", target, value, ...(value === REDACTED ? { sensitive: true } : {}) });
    }
  }
  function input(event: Event) {
    if (!event.isTrusted) return;
    const field = fieldOf(event.target);
    const target = field && selector(field);
    if (!field || !target) return;
    const value = dirty.get(field)?.value === REDACTED || isSensitive(field)
      ? REDACTED : redactText("value" in field ? field.value : field.innerText);
    dirty.set(field, { target, value });
  }
  function change(event: Event) {
    const field = event.isTrusted && fieldOf(event.target);
    if (field) flush(field);
  }
  function click(event: Event) {
    if (!event.isTrusted || !(event.target instanceof Element)) return;
    flush();
    const control = event.target.closest("a,button,input,select,textarea,label,[role=button],[role=link]") ?? event.target;
    const target = selector(control);
    if (target) send({ kind: "click", target });
  }
  function press(event: Event) {
    if (!(event instanceof KeyboardEvent) || !event.isTrusted || event.isComposing || event.repeat || !commandKey.test(event.key)) return;
    const field = fieldOf(event.target);
    // Editing keys belong to the completed fill.
    if (field && /^(?:Backspace|Delete|Arrow|Home|End)/.test(event.key)) return;
    flush();
    const target = event.target instanceof Element ? selector(event.target) : undefined;
    const key = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.metaKey && "Meta", event.shiftKey && "Shift", event.key]
      .filter(Boolean).join("+");
    send({ kind: "press", key, ...(target ? { target } : {}) });
  }
  const leave = () => flush();
  function listeners(on: boolean) {
    const method = on ? "addEventListener" : "removeEventListener";
    window[method]("input", input, true);
    window[method]("change", change, true);
    window[method]("focusout", change, true);
    window[method]("click", click, true);
    window[method]("keydown", press, true);
    window[method]("pagehide", leave, true);
  }
  ipcRenderer.on("teach.state", (_, next: string | undefined) => {
    if (id === next) return;
    if (id) listeners(false);
    dirty.clear();
    id = next;
    if (id) {
      listeners(true);
      navigate();
    }
  });
  ipcRenderer.on("teach.navigate", () => navigate());
  ipcRenderer.on("teach.stop", (_, ending: string) => {
    if (id === ending) {
      flush();
      listeners(false);
      id = undefined;
    }
    ipcRenderer.send("teach.stopped", ending);
  });
  ipcRenderer.send("teach.ready");
}
