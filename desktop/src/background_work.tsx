import { useEffect, useRef } from "react";
import { MachineBadge, MessageSquare, Terminal, X } from "./icons";
import { elapsed, type Background } from "./message";
// Details: each piece of work the turn waits on, what it runs in full, and a way to stop it or, for a side thread, to
// go to it. The backdrop and the close button shut it, and Escape (below).
export function BackgroundWork({ work, now, close, stop, open }: {
  work: Background[];
  now: number;
  close: () => void;
  // Left out when nothing can stop this work.
  stop?: (w: Background) => void;
  open?: (w: Background) => void;
}) {
  return (
    <div className="mask" onMouseDown={(e) => {
      if (e.target === e.currentTarget) close();
    }}>
      <div className="dialog backgroundWork enter" role="dialog" aria-modal="true" aria-label="Background work" tabIndex={-1}>
        <div className="bgHead">
          <h2>Background work</h2>
          <button type="button" className="close" title="Close" aria-label="Close" autoFocus onClick={close}>
            <X />
          </button>
        </div>
        {work.map((w) => {
          const text = w.kind === "command"
            ? [w.detail, w.output].filter(Boolean).join("\n\n")
            : [w.detail, w.model && "Model  " + w.model].filter(Boolean).join("\n\n");
          return (
            <section key={w.id} className="bgItem">
              <div className="bgLine">
                {w.kind === "command" ? <Terminal /> : <MessageSquare />}
                <span className="bgTitle truncate" title={w.title}>{w.title}</span>
                <MachineBadge name={w.machine} />
                <span className="bgState">{w.kind === "command" || w.independent ? "Running" : "Waiting"}</span>
                {w.since !== undefined && <span className="clock">{elapsed(w.since, now)}</span>}
              </div>
              {text && <pre className="bgDetail">{text}</pre>}
              <div className="bgActions">
                {w.kind === "thread" && open && <button type="button" className="sq" onClick={() => open(w)}>Open</button>}
                {text && (
                  <button type="button" className="sq" onClick={() => void navigator.clipboard?.writeText(text).catch(() => {})}>
                    Copy
                  </button>
                )}
                {stop && <button type="button" className="sq" onClick={() => stop(w)}>Stop</button>}
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}
// Escape shuts Details wherever focus is, before any menu or drawer under it hears the key.
export const escapeCloses = (close: () => void) => (e: KeyboardEvent) => {
  if (e.key !== "Escape") return;
  e.preventDefault();
  e.stopImmediatePropagation();
  close();
};
export default function Details(props: Parameters<typeof BackgroundWork>[0]) {
  // The clock redraws it every second: the listener reads the newest close instead of being added again.
  const close = useRef(props.close);
  close.current = props.close;
  useEffect(() => {
    const key = escapeCloses(() => close.current());
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, []);
  return <BackgroundWork {...props} />;
}
