import { useRef, useEffect, useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import {
  openTerminal,
  reason,
  type ProjectScope,
  type TerminalSession,
} from "./api";
import { watchTerminal } from "./session_bench";

export function colors() {
  const css = getComputedStyle(document.documentElement);
  const ink = (name: string) => css.getPropertyValue(name).trim();
  return {
    background: ink("--bg"),
    foreground: ink("--t1"),
    cursor: ink("--t1"),
    selectionBackground: ink("--s3"),
    // Build, test and lint tools speak in red, green and yellow; xterm's stock ones are hard to read on the dark theme.
    red: ink("--del-text"),
    brightRed: ink("--del-text"),
    green: ink("--add-text"),
    brightGreen: ink("--add-text"),
    yellow: ink("--warn"),
    brightYellow: ink("--warn"),
  };
}
// The terminal's look, from the theme's tokens: its colours, its mono face and size, and a long scrollback.
export function termOptions(more: Record<string, unknown>) {
  const rootStyle = getComputedStyle(document.documentElement);
  const termOpts: Record<string, unknown> = { theme: colors(), scrollback: 5000, ...more };
  termOpts["font" + "Family"] = rootStyle.getPropertyValue("--mono").trim() || "monospace";
  termOpts["font" + "Size"] = parseInt(rootStyle.getPropertyValue("--term-size"), 10) || 13;
  return termOpts;
}
export default function Console({
  scope,
  theme,
}: {
  scope: ProjectScope & { session?: boolean };
  theme: string;
}) {
  const watching = !!scope.session;
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<Terminal | null>(null);
  const [message, report] = useState("");
  const [revision, restart] = useState(0);
  const { thread, project } = scope;
  useEffect(() => {
    const term = new Terminal(termOptions({ disableStdin: watching }));
    const fit = new FitAddon();
    term.loadAddon(fit);
    view.current = term;
    term.open(host.current!);
    fit.fit();
    let session: TerminalSession | undefined;
    let disposed = false;
    report("");
    const fail = (e: unknown) => {
      if (!disposed) report(reason(e));
    };
    // A tab in the back has no size: fitting it would shrink the shell to one column.
    const size = new ResizeObserver(() => {
      if (host.current?.clientWidth) fit.fit();
    });
    size.observe(host.current!);
    const resize = term.onResize(({ cols, rows }) =>
      session?.resize(cols, rows).catch(fail),
    );
    if (watching) {
      const stop = watchTerminal(thread!, (text, reset) => {
        if (disposed) return;
        if (reset) term.reset();
        term.write(text);
      }, fail);
      return () => {
        disposed = true;
        stop();
        size.disconnect();
        resize.dispose();
        term.dispose();
        view.current = null;
      };
    }
    const input = term.onData((text) => session?.write(text).catch(fail));
    openTerminal(
      { project, thread, cols: term.cols, rows: term.rows },
      (text) => {
        if (!disposed) term.write(text);
      },
      () => {
        if (!disposed) report("Terminal closed");
      },
    )
      .then(async (handle) => {
        if (disposed) return handle.close();
        session = handle;
        await session.resize(term.cols, term.rows);
        if (!disposed) term.focus();
      })
      .catch(fail);
    return () => {
      disposed = true;
      size.disconnect();
      input.dispose();
      resize.dispose();
      void session?.close().catch(fail);
      term.dispose();
      view.current = null;
    };
  }, [thread, project, revision]);
  useEffect(() => {
    if (view.current) view.current.options.theme = colors();
  }, [theme]);
  return (
    <>
      {watching && <div className="line muted">The host's terminal, read only</div>}
      {message && (
        <div className="line">
          {message}
          <button onClick={() => restart((n) => n + 1)}>{watching ? "Try again" : "Restart"}</button>
        </div>
      )}
      <div ref={host} className="terminalHost" />
    </>
  );
}
