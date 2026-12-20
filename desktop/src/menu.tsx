import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Placement, VirtualElement } from "@floating-ui/dom";
import { Check, ModeGlyph } from "./icons";

const items = (root: HTMLElement) => [
  ...root.querySelectorAll<HTMLElement>("button:not(:disabled):not([tabindex='-1'])"),
];

// A pick in a keep-open menu hands focus to its radio group (the effort row
// under a model list) and cues it, so the next choice is one key or click away.
function handOn(root: HTMLElement, picked: HTMLElement) {
  if (picked.closest("[role='radiogroup']") || picked.hasAttribute("aria-pressed") || picked.hasAttribute("aria-expanded")) return;
  requestAnimationFrame(() => {
    const next = root.querySelector<HTMLElement>("[role='radiogroup'] [aria-checked='true']");
    const group = next?.closest<HTMLElement>("[role='radiogroup']");
    if (!next || !group) {
      // A model without effort replaces its focused row with the model button.
      if (!root.contains(document.activeElement)) items(root)[0]?.focus({ preventScroll: true });
      return;
    }
    next.focus({ preventScroll: true });
    group.classList.remove("cue");
    void group.offsetWidth;
    group.classList.add("cue");
  });
}

// Where a floating menu opens: a point in the window. `end` puts the menu's
// right edge on the point, for a menu that drops from a button's right edge.
// `rect` is the button it drops from, so a menu with no room below opens above
// the button rather than over it.
type Box = Pick<DOMRect, "x" | "y" | "width" | "height">;
export type Point = { x: number; y: number; end?: boolean; rect?: Box };

// Floating UI keeps a floating surface in the window: it flips to the other
// side of its anchor when that side has no room and shifts along it. It loads
// after the launch chunk, when the window is idle; a surface that opens before
// it is in keeps the plain clamp to the window until it lands.
let floating: Promise<typeof import("@floating-ui/dom")> | undefined;
const loadFloating = () => (floating ??= import("@floating-ui/dom"));
if (typeof requestIdleCallback === "function") requestIdleCallback(() => void loadFloating());
export async function place(anchor: Element | VirtualElement, surface: HTMLElement, placement: Placement, gap = 0) {
  const { computePosition, flip, shift, offset } = await loadFloating();
  // The window edge a surface keeps clear of.
  const padding = 8;
  const { x, y } = await computePosition(anchor, surface, {
    strategy: "fixed",
    placement,
    middleware: [offset(gap), flip({ padding }), shift({ padding })],
  });
  surface.style.left = x + "px";
  surface.style.top = y + "px";
}
// A point, or the button under it, as Floating UI's anchor.
export function anchorAt(at: Point): VirtualElement {
  const [width, height] = [0, 0];
  const r = at.rect || { x: at.x, y: at.y, width, height };
  const box = { ...r, left: r.x, top: r.y, right: r.x + r.width, bottom: r.y + r.height };
  return { getBoundingClientRect: () => box };
}

// The point a context menu opens at: the pointer, or under the element when the
// keyboard (Shift+F10 or the menu key) asked, since that event has no pointer.
export function pointOf(e: React.MouseEvent<HTMLElement>): Point {
  if (e.clientX || e.clientY) return { x: e.clientX, y: e.clientY };
  const r = e.currentTarget.getBoundingClientRect();
  return { x: r.left + 12, y: r.bottom + 4 };
}

// The point under a button's right edge, for its "..." menu.
export function under(el: HTMLElement): Point {
  const { x, y, width, height, right, bottom } = el.getBoundingClientRect();
  return { x: right, y: bottom + 4, end: true, rect: { x, y, width, height } };
}

// One floating surface for every popover: focus moves in on open and back to
// the trigger on close; arrows, Home and End rove; Escape closes. With
// keepOpenOnPick the caller does not close on a pick, and the menu says so.
// With `at` the menu floats over the window at that point (a right-click or a
// "..." menu): Floating UI flips and shifts it to stay inside the window, and it
// closes on a press outside, a scroll, a resize or the window losing focus.
// A search field in the menu hands ArrowDown to the first row under it.
export function Menu({
  label,
  role = "group",
  dismissOnScroll = "any",
  close,
  className = "",
  keepOpenOnPick = false,
  at,
  children,
}: {
  label: string;
  role?: "group" | "menu";
  dismissOnScroll?: "any" | "input";
  close: () => void;
  className?: string;
  keepOpenOnPick?: boolean;
  at?: Point;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const shut = useRef(close);
  shut.current = close;
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const root = ref.current!;
    (root.querySelector<HTMLElement>("input[type='search']") ||
      root.querySelector<HTMLElement>("[data-current]") ||
      items(root)[0] || (role === "menu" ? root : null)
    )?.focus({ preventScroll: true });
    return () => {
      if (!document.activeElement || document.activeElement === document.body)
        opener?.focus({ preventScroll: true });
    };
  }, []);
  useLayoutEffect(() => {
    if (!at) return;
    const root = ref.current!;
    const w = root.offsetWidth,
      h = root.offsetHeight;
    const left = at.end ? at.x - w : at.x;
    root.style.left = Math.max(8, Math.min(left, innerWidth - w - 8)) + "px";
    root.style.top =
      Math.max(8, at.y + h + 8 > innerHeight ? at.y - h - (at.end ? 40 : 0) : at.y) + "px";
    const position = () => void place(anchorAt(at), root, at.end ? "bottom-end" : "bottom-start", at.rect ? 4 : 0);
    const observer = new ResizeObserver(position);
    observer.observe(root);
    position();
    const outside = (e: Event) => {
      const target = e.target as Element;
      if (root.contains(target)) return;
      // The trigger that opened this menu closes it with its own click.
      if (e.type === "pointerdown" && target.closest?.("[data-trigger][aria-expanded='true']")) return;
      shut.current();
    };
    const away = () => shut.current();
    // A scroll from before the menu opened may arrive after it mounted. File cards
    // also move as the transcript streams, so listen for new input outside the menu.
    const scrollKey = (e: KeyboardEvent) => {
      if (!e.defaultPrevented && ["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "].includes(e.key))
        outside(e);
    };
    document.addEventListener("pointerdown", outside, true);
    if (dismissOnScroll === "input") {
      document.addEventListener("wheel", outside, { capture: true, passive: true });
      document.addEventListener("touchmove", outside, { capture: true, passive: true });
      document.addEventListener("keydown", scrollKey);
    } else document.addEventListener("scroll", outside, true);
    window.addEventListener("resize", away);
    window.addEventListener("blur", away);
    return () => {
      observer.disconnect();
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("scroll", outside, true);
      document.removeEventListener("wheel", outside, true);
      document.removeEventListener("touchmove", outside, true);
      document.removeEventListener("keydown", scrollKey);
      window.removeEventListener("resize", away);
      window.removeEventListener("blur", away);
    };
  }, [at?.x, at?.y, at?.end, dismissOnScroll]);
  const menu = (
    <div
      ref={ref}
      role={role}
      tabIndex={role === "menu" ? -1 : undefined}
      aria-label={label}
      className={"menu " + (at ? "floating " : "") + className}
      style={at ? { position: "fixed", left: at.x, top: at.y, bottom: "auto" } : undefined}
      data-keep-open={keepOpenOnPick || undefined}
      onContextMenu={at ? (e) => e.preventDefault() : undefined}
      onClick={(e) => {
        const picked = (e.target as HTMLElement).closest("button");
        if (keepOpenOnPick && picked) handOn(ref.current!, picked);
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
          return;
        }
        const list = items(ref.current!);
        if ((e.target as HTMLElement).tagName === "INPUT") {
          if (e.key !== "ArrowDown" || !list.length) return;
          e.preventDefault();
          list[0].focus();
          return;
        }
        const at = list.indexOf(document.activeElement as HTMLElement);
        const next = (
          {
            ArrowDown: at + 1,
            ArrowUp: at < 0 ? list.length - 1 : at - 1,
            Home: 0,
            End: list.length - 1,
          } as Record<string, number>
        )[e.key];
        if (next === undefined || !list.length) return;
        e.preventDefault();
        list[(next + list.length) % list.length].focus();
      }}
    >
      {children}
    </div>
  );
  return at ? createPortal(menu, document.body) : menu;
}

// A right-click or "..." menu over one of several rows: which row, and where.
export function useFloating<T>() {
  const [open, set] = useState<{ at: Point; item: T }>();
  return {
    open,
    close: () => set(undefined),
    show: (item: T, at: Point) => set({ at, item }),
  };
}

// A provider's permission modes in its CLI's own words, as the backend's `access` lists them (null: it has none).
export type Mode = { id: string; label: string; detail: string; kind: string };
export type Modes = { provider: string; selected: string; default: string; modes: Mode[] };

// The mode a run takes. A thread keeps its own; a new thread takes the one kept for its provider while that provider
// still offers it, else the provider's default. Modes read for another provider than `provider` are not in force.
export function currentMode(
  access: Modes | null | undefined,
  kept: Record<string, string>,
  thread?: string,
  provider?: string,
) {
  if (!access?.modes.length || (provider && access.provider !== provider)) return undefined;
  const pick = thread ? access.selected : kept[access.provider];
  const of = (id?: string) => access.modes.find((m) => m.id === id);
  return of(pick) || of(access.default) || access.modes[0];
}

export function modeForSend(mode: Mode | undefined, kept: string | undefined) {
  // Until discovery finishes, let the engine validate the saved pick. A displayed fallback isn't a pick.
  return mode && mode.id !== kept ? undefined : kept;
}

// The composer's corner: the mode in force as a glyph. It opens the provider's modes by their own names; a pick is
// kept for that provider, so it is set once. Shift+Tab steps to the next mode, as it does in the CLIs.
export function ModePicker({
  access,
  current,
  open,
  show,
  pick,
}: {
  access: Modes;
  current: Mode;
  open: boolean;
  show: (on: boolean) => void;
  pick: (id: string) => void;
}) {
  const step = () =>
    pick(access.modes[(access.modes.findIndex((m) => m.id === current.id) + 1) % access.modes.length].id);
  return (
    <>
      <button
        type="button"
        className="modePick"
        data-trigger
        data-kind={current.kind}
        aria-label={"Permissions: " + current.label}
        aria-expanded={open}
        title={current.label + " (Shift+Tab)"}
        onClick={() => show(!open)}
      >
        <ModeGlyph kind={current.kind} />
      </button>
      {open && (
        <Menu label="Permissions" className="modeMenu" close={() => show(false)}>
          <div className="menu-h">
            Permissions <kbd>Shift+Tab</kbd>
          </div>
          <div
            role="radiogroup"
            aria-label="Permissions"
            onKeyDown={(e) => {
              if (e.key !== "Tab" || !e.shiftKey) return;
              e.preventDefault();
              step();
            }}
          >
            {access.modes.map((m) => (
              <button
                key={m.id}
                type="button"
                className="item"
                role="radio"
                aria-checked={m.id === current.id}
                data-current={m.id === current.id || undefined}
                title={m.detail}
                onClick={() => {
                  pick(m.id);
                  show(false);
                }}
              >
                <ModeGlyph kind={m.kind} />
                <span className="itemText">
                  <span className="truncate">{m.label}</span>
                  <small className="truncate">{m.detail}</small>
                </span>
                {m.id === current.id && <Check className="itemCheck" />}
              </button>
            ))}
          </div>
        </Menu>
      )}
    </>
  );
}

// A menu row: icon, label, an optional quiet hint, and a check for the current value.
export function Item({
  icon: Icon,
  label,
  hint,
  current,
  tone,
  aside,
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  icon?: React.ComponentType;
  label: string;
  hint?: React.ReactNode;
  current?: boolean;
  tone?: "danger";
  // A reading at the row's end, before the check.
  aside?: React.ReactNode;
}) {
  return (
    <button
      type="button"
      className={tone ? "item " + tone : "item"}
      aria-label={label}
      data-current={current || undefined}
      {...rest}
    >
      {Icon && <Icon />}
      <span className="itemText">
        <span className="truncate">{label}</span>
        {hint && <small className="truncate">{hint}</small>}
      </span>
      {aside}
      {current && <Check className="itemCheck" />}
    </button>
  );
}
