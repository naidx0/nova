import { useEffect, useRef, useState, type ReactNode } from "react";
import { reason, rpc, type OutputAction, type OutputApp, type OutputRef } from "./api";
import { ArrowLeft, ChevronRight, Ellipsis } from "./icons";
import { Item, Menu, pointOf, under, type Point } from "./menu";
import { notice } from "./message_base";

// Keep the trigger beside the card's primary button. Both it and the card's context menu use the same identity.
export function OutputCard({ file, name, preview, openPage, className, as: Tag = "div", children }: {
  file?: OutputRef;
  openPage?: (path?: string) => void;
  name: string;
  preview: (path?: string) => void;
  className: string;
  as?: "div" | "section";
  children: (trigger: ReactNode) => ReactNode;
}) {
  const [at, show] = useState<Point>();
  const label = "File actions for " + name;
  const trigger = file && (
    <button type="button" className="artAct" data-trigger aria-label={label} title="File actions"
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.currentTarget.focus({ preventScroll: true });
      }}
      aria-haspopup="menu" aria-expanded={!!at} onClick={(e) => show(at ? undefined : under(e.currentTarget))}>
      <Ellipsis />
    </button>
  );
  return (
    <Tag className={className} onContextMenu={file ? (e) => {
      if (e.defaultPrevented) return;
      e.preventDefault();
      e.stopPropagation();
      show(pointOf(e));
    } : undefined}>
      {children(trigger)}
      {file && at && <Actions key={JSON.stringify(file)} file={file} at={at} close={() => show(undefined)}
        preview={preview} openPage={openPage} label={label} />}
    </Tag>
  );
}

function unavailable(error: unknown) {
  const message = reason(error);
  if (/another computer|host's computer/.test(message)) return "On another computer";
  if (message.includes("Stored output is incomplete")) return "Saved copy is incomplete";
  if (message.includes("Stored output is unavailable")) return "Saved copy unavailable";
  if (message.includes("holds secrets")) return "Protected file";
  if (message.includes("outside the")) return "Outside the thread folder";
  if (/File not found|is not there/.test(message)) return "File not found";
  return "File unavailable";
}

function Actions({ file, at, close, preview, openPage, label }: {
  openPage?: (path?: string) => void;
  file: OutputRef; at: Point; close: () => void; preview: (path?: string) => void; label: string;
}) {
  const [apps, list] = useState<OutputApp[]>();
  const [back, returning] = useState(false);
  const pending = useRef(0);
  const [state, setState] = useState<string | { opens: boolean; path: string; stored?: boolean }>("checking");
  const [loading, setLoading] = useState(false);
  useEffect(() => {
    let live = true;
    void rpc("output_file", file).then(
      (found) => { if (live) setState(found); },
      (error) => { if (live) setState(unavailable(error)); },
    );
    return () => { live = false; pending.current++; };
  }, []);
  const ready = typeof state !== "string";
  const canOpen = ready && state.opens;
  const mac = window.nova.platform === "darwin";
  const parent = () => { list(undefined); returning(true); };
  async function pick(action: OutputAction, id?: string) {
    const request = ++pending.current;
    if (action === "apps") setLoading(true);
    else close();
    try {
      const found = await window.nova.outputAction(file, action, id);
      if (action === "apps" && Array.isArray(found) && request === pending.current) {
        setLoading(false);
        if (found.length) list(found);
        else await pick("with");
      }
      if (action === "look" && !mac && found && !Array.isArray(found)) preview("path" in found ? found.path : undefined);
    } catch (error) {
      if (action === "apps" && request !== pending.current) return;
      close();
      notice.background("fail", reason(error));
    }
  }
  const item = (action: OutputAction, title: string) =>
    <Item role="menuitem" disabled={!ready} label={title} onClick={() => pick(action)} />;
  return (
    <Menu key={apps ? "apps" : ready ? "ready" : state} role="menu" dismissOnScroll="input" label={apps ? "Open With" : label}
      className="outputMenu" at={at} close={close}>
      {apps ? <>
        {apps.map(({ id, name }) => (
          <Item role="menuitem" key={id} label={name} title={id} onClick={() => pick("with", id)}
            onKeyDown={(e) => { if (e.key === "ArrowLeft") parent(); }} />
        ))}
        <Item role="menuitem" label="Choose another app" onClick={() => pick("with")}
          onKeyDown={(e) => { if (e.key === "ArrowLeft") parent(); }} />
        <Item role="menuitem" icon={ArrowLeft} label="Back" onClick={parent}
          onKeyDown={(e) => { if (e.key === "ArrowLeft") parent(); }} />
      </> : <>
        {!ready && <div className="menu-h">{state === "checking" ? "Checking file…" : state}</div>}
        {ready && state.stored && <div className="menu-h">Saved copy</div>}
        {openPage ? (
          <Item role="menuitem" disabled={!ready} label="Open in Nova" onClick={() => {
            close();
            if (ready) openPage(state.stored ? undefined : state.path);
          }} />
        ) : <>
          {(!ready || canOpen) && item("open", "Open")}
          <button type="button" role="menuitem" className="item" aria-label="Open With" aria-haspopup="menu"
            disabled={!canOpen} aria-busy={loading}
            data-current={back || undefined} onClick={() => !loading && pick("apps")}
            onKeyDown={(e) => { if (e.key === "ArrowRight" && canOpen && !loading) void pick("apps"); }}>
            <span className="itemText">{loading ? "Loading apps…" : "Open With"}</span><ChevronRight />
          </button>
        </>}
        {item("look", "Quick Look")}
        {item("show", mac ? "Show in Finder" : "Show in Explorer")}
        <div className="menu-sep" role="separator" />
        {item("copy", "Copy file")}
        {item("path", "Copy path")}
        {mac && item("share", "Share")}
      </>}
    </Menu>
  );
}
