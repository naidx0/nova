import { useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown } from "./icons";

type Option = string | { value: string; label: string };
export function SelectPill({
  label,
  options,
  value,
  onChange,
  disabled,
  inline,
  name,
}: {
  label: string;
  options: Option[];
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  inline?: boolean;
  name?: string;
}) {
  const id = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [cursor, point] = useState<number | null>(null);
  const items = options.map((o) =>
    typeof o === "string" ? { value: o, label: o } : o,
  );
  const selected = items.findIndex((o) => o.value === value);
  const open = cursor !== null && !disabled && items.length > 0;
  useLayoutEffect(() => {
    if (!open) return;
    const anchor = trigger.current!,
      menu = list.current!;
    function place() {
      const rect = anchor.getBoundingClientRect();
      const above = rect.top,
        below = innerHeight - rect.bottom;
      const up = below < menu.scrollHeight + 16 && above > below;
      menu.style.maxHeight = Math.max(0, (up ? above : below) - 16) + "px";
      menu.style.top =
        (up ? rect.top - menu.offsetHeight - 6 : rect.bottom + 6) + "px";
      menu.style.left =
        Math.max(
          8,
          Math.min(
            innerWidth - menu.offsetWidth - 8,
            rect.right - menu.offsetWidth,
          ),
        ) + "px";
    }
    function outside(e: Event) {
      if (
        !menu.contains(e.target as Node) &&
        !anchor.contains(e.target as Node)
      )
        point(null);
    }
    if (!inline) {
      place();
      window.addEventListener("resize", place);
      window.addEventListener("scroll", place, true);
    }
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("focusin", outside, true);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("focusin", outside, true);
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open, items.length, inline]);
  useLayoutEffect(() => {
    if (open)
      list.current?.children[cursor]?.scrollIntoView({ block: "nearest" });
  }, [open, cursor]);
  function choose(i: number) {
    point(null);
    if (items[i] && i !== selected) onChange(items[i].value);
  }
  const show = (menu: React.ReactElement) => inline ? menu : createPortal(menu, document.body);
  return (
    <>
      {name && <input type="hidden" name={name} value={value} />}
      <button
        ref={trigger}
        type="button"
        className="pill shrink-0 gap-1.5! px-2.5! text-(color:--t1)! [.sheet_&]:min-h-6.5!"
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        aria-activedescendant={open ? id + "-" + cursor : undefined}
        disabled={disabled || !items.length}
        onClick={() => point(open ? null : Math.max(selected, 0))}
        onKeyDown={(e) => {
          const key = e.key,
            n = items.length;
          if (key === "Tab") {
            point(null);
            return;
          }
          if (key === "Escape" && open) point(null);
          else if (key === "ArrowDown" || key === "ArrowUp") {
            point(
              open
                ? (cursor + (key === "ArrowDown" ? 1 : -1) + n) % n
                : Math.max(0, selected),
            );
          } else if (key === "Home") point(0);
          else if (key === "End") point(n - 1);
          else if (open && (key === "Enter" || key === " ")) choose(cursor);
          else if (
            key.length === 1 &&
            key !== " " &&
            !e.altKey &&
            !e.ctrlKey &&
            !e.metaKey
          ) {
            const i = items.findIndex((o) =>
              o.label.toLowerCase().startsWith(key.toLowerCase()),
            );
            if (i >= 0) point(i);
          } else return;
          e.preventDefault();
          e.stopPropagation();
        }}
      >
        <span className="truncate">
          {items[selected]?.label || value || "Choose"}
        </span>
        <ChevronDown className="ml-auto muted size-3!" />
      </button>
      {open &&
        show(
          <div
            ref={list}
            id={id}
            role="listbox"
            aria-label={label}
            className="menu enter"
            style={inline ? undefined : {
              position: "fixed",
              bottom: "auto",
              maxWidth: "calc(100vw - 1rem)",
            }}
            onMouseDown={(e) => e.preventDefault()}
          >
            {items.map((o, i) => (
              <button
                key={o.value}
                tabIndex={-1}
                type="button"
                role="option"
                id={id + "-" + i}
                aria-selected={selected === i}
                style={{ background: cursor === i ? "var(--s2)" : undefined }}
                onPointerMove={() => point(i)}
                onClick={() => choose(i)}
              >
                <span className="truncate">{o.label}</span>
                {selected === i && <Check className="ml-auto" />}
              </button>
            ))}
          </div>,
        )}
    </>
  );
}
