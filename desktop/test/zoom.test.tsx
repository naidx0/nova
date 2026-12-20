import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

type Key = { key: string; code?: string; ctrlKey?: boolean; metaKey?: boolean; shiftKey?: boolean; altKey?: boolean; isComposing?: boolean };
type Listener = { fn: (event: any) => void; capture: boolean };

// The real preload in a window whose keydown runs capture listeners, then the focused element's own handler (a
// terminal or editor that owns the key calls preventDefault), then bubble listeners.
function window(platform: string) {
  const listeners: Record<string, Listener[]> = {};
  const zoom = { level: 0, sets: 0 };
  runInNewContext(readFileSync(new URL("../preload.cjs", import.meta.url), "utf8"), {
    process: { platform },
    require: () => ({
      contextBridge: { exposeInMainWorld() {} },
      ipcRenderer: { once() {} },
      webFrame: {
        getZoomLevel: () => zoom.level,
        setZoomLevel: (level: number) => { zoom.level = level; zoom.sets++; },
      },
    }),
    window: {
      addEventListener: (type: string, fn: (event: any) => void, options?: boolean | { capture?: boolean }) =>
        (listeners[type] ??= []).push({ fn, capture: options === true || (typeof options === "object" && !!options.capture) }),
    },
  });
  const press = (key: Key, owner?: (event: any) => void) => {
    const event = { ...key, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } };
    const all = listeners.keydown ?? [];
    for (const l of all) if (l.capture) l.fn(event);
    owner?.(event);
    for (const l of all) if (!l.capture) l.fn(event);
    return event;
  };
  return { zoom, press };
}

const shortcuts = [
  ["darwin", "metaKey"],
  ["win32", "ctrlKey"],
  ["linux", "ctrlKey"],
] as const;

test("the platform zoom shortcuts zoom the window in, out and back to 100%, keypad included", () => {
  for (const [platform, mod] of shortcuts) {
    const { zoom, press } = window(platform);
    const step = (key: Key) => {
      const sets = zoom.sets;
      const event = press({ ...key, [mod]: true });
      assert.equal(zoom.sets, sets + 1, `${platform} ${key.code} zooms exactly once`);
      assert.ok(event.defaultPrevented, `${platform} ${key.code} is not also handled by a menu`);
      return zoom.level;
    };
    assert.equal(step({ key: "=", code: "Equal" }), 0.5, platform);
    assert.equal(step({ key: "+", code: "Equal", shiftKey: true }), 1, platform);
    assert.equal(step({ key: "+", code: "NumpadAdd" }), 1.5, platform);
    assert.equal(step({ key: "-", code: "Minus" }), 1, platform);
    assert.equal(step({ key: "_", code: "Minus", shiftKey: true }), 0.5, platform);
    assert.equal(step({ key: "-", code: "NumpadSubtract" }), 0, platform);
    assert.equal(step({ key: "-", code: "Minus" }), -0.5, platform);
    assert.equal(step({ key: "0", code: "Digit0" }), 0, platform);
    step({ key: "=", code: "Equal" });
    assert.equal(step({ key: "0", code: "Numpad0" }), 0, platform);
  }
});

test("zoom stops at the page zoom limits instead of piling up presses", () => {
  const { zoom, press } = window("win32");
  for (let i = 0; i < 40; i++) press({ key: "=", code: "Equal", ctrlKey: true });
  const top = zoom.level;
  assert.ok(top > 0 && top <= 9);
  press({ key: "-", code: "Minus", ctrlKey: true });
  assert.equal(zoom.level, top - 0.5);
  for (let i = 0; i < 40; i++) press({ key: "-", code: "Minus", ctrlKey: true });
  assert.ok(zoom.level < 0 && zoom.level >= -8);
});

test("other keys, other modifiers and keys a terminal or editor owns leave zoom alone", () => {
  for (const [platform, mod] of shortcuts) {
    const other = mod === "metaKey" ? "ctrlKey" : "metaKey";
    const { zoom, press } = window(platform);
    const untouched = (key: Key, owner?: (event: any) => void) => {
      const event = press(key, owner);
      assert.equal(zoom.sets, 0, `${platform} ${JSON.stringify(key)}`);
      return event;
    };
    untouched({ key: "=", code: "Equal" });
    untouched({ key: "-", code: "Minus", [other]: true });
    untouched({ key: "=", code: "Equal", [mod]: true, altKey: true });
    untouched({ key: "=", code: "Equal", [mod]: true, [other]: true });
    untouched({ key: "k", code: "KeyK", [mod]: true });
    untouched({ key: "1", code: "Digit1", [mod]: true });
    untouched({ key: "=", code: "Equal", [mod]: true, isComposing: true });
    // A terminal that sends Ctrl+- to its shell keeps it, and its event is not handled a second time.
    const owned = untouched({ key: "-", code: "Minus", [mod]: true }, (event) => event.preventDefault());
    assert.ok(owned.defaultPrevented);
  }
});
