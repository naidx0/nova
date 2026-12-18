import { useRef, useEffect, useState, type KeyboardEvent } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon, type ISearchOptions, type ISearchResultChangeEvent } from "@xterm/addon-search";
import "@xterm/xterm/css/xterm.css";
import "./terminal.css";
import {
  openTerminal,
  reason,
  type ProjectScope,
  type TerminalSession,
} from "./api";
import { ChevronDown, Search, X } from "./icons";
import { watchTerminal } from "./session_bench";

const matchLimit = 1000;
const emptyResults = { resultIndex: -1, resultCount: 0 };

export function colors(css = getComputedStyle(document.documentElement)) {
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
  const termOpts: Record<string, unknown> = { theme: colors(rootStyle), scrollback: 5000, ...more };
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
  const search = useRef<SearchAddon | null>(null);
  const decorations = useRef<ISearchOptions["decorations"]>(undefined);
  const field = useRef<HTMLInputElement>(null);
  const [finding, showFind] = useState(false);
  const [query, setQuery] = useState("");
  const [matchCase, setMatchCase] = useState(false);
  const [results, setResults] = useState<ISearchResultChangeEvent>(emptyResults);
  const [message, report] = useState("");
  const [revision, restart] = useState(0);
  const { thread, project } = scope;
  useEffect(() => {
    const term = new Terminal(termOptions({ disableStdin: watching, allowProposedApi: true }));
    const fit = new FitAddon();
    term.loadAddon(fit);
    view.current = term;
    term.open(host.current!);
    fit.fit();
    showFind(false);
    setQuery("");
    setResults(emptyResults);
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
    const dispose = () => {
      disposed = true;
      size.disconnect();
      resize.dispose();
      term.dispose();
      view.current = null;
      search.current = null;
    };
    if (watching) {
      const stop = watchTerminal(thread!, (text, reset) => {
        if (disposed) return;
        if (reset) term.reset();
        term.write(text);
      }, fail);
      return () => {
        stop();
        dispose();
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
        if (!disposed && !search.current) term.focus();
      })
      .catch(fail);
    return () => {
      input.dispose();
      dispose();
      void session?.close().catch(fail);
    };
  }, [thread, project, revision, watching]);

  function find(text: string, backward = false, incremental = false, caseSensitive = matchCase) {
    const addon = search.current;
    if (!addon) return;
    const options = { caseSensitive, incremental, decorations: decorations.current };
    if (backward) addon.findPrevious(text, options);
    else addon.findNext(text, options);
  }

  useEffect(() => {
    const css = getComputedStyle(document.documentElement);
    decorations.current = {
      matchBackground: css.getPropertyValue("--s2").trim(),
      matchOverviewRuler: css.getPropertyValue("--t3").trim(),
      activeMatchBackground: css.getPropertyValue("--s3").trim(),
      activeMatchBorder: css.getPropertyValue("--t2").trim(),
      activeMatchColorOverviewRuler: css.getPropertyValue("--t1").trim(),
    };
    if (view.current) view.current.options.theme = colors(css);
    if (search.current && query) {
      search.current.clearDecorations();
      find(query, true, true);
    }
  }, [theme]);
  useEffect(() => {
    if (finding) field.current?.focus();
  }, [finding]);

  function closeFind() {
    search.current?.dispose();
    search.current = null;
    if (query) view.current?.clearSelection();
    showFind(false);
    setQuery("");
    setResults(emptyResults);
    view.current?.focus();
  }

  function findKeys(event: KeyboardEvent) {
    if (event.nativeEvent.isComposing) return;
    if ((event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === "f") {
      const term = view.current;
      if (!term) return;
      event.preventDefault();
      event.stopPropagation();
      if (search.current) {
        field.current?.select();
        return;
      }
      const addon = new SearchAddon({ highlightLimit: matchLimit + 1 });
      term.loadAddon(addon);
      addon.onDidChangeResults(setResults);
      search.current = addon;
      showFind(true);
    } else if (event.key === "Escape" && search.current) {
      event.preventDefault();
      event.stopPropagation();
      closeFind();
    }
  }

  const { resultIndex, resultCount } = results;
  const count = resultCount > matchLimit ? matchLimit + "+ matches"
    : resultIndex >= 0 ? `${resultIndex + 1} / ${resultCount}`
      : `${resultCount} matches`;

  return (
    <>
      {watching && <div className="line muted">The host's terminal, read only</div>}
      {message && (
        <div className="line">
          {message}
          <button onClick={() => restart((n) => n + 1)}>{watching ? "Try again" : "Restart"}</button>
        </div>
      )}
      {finding && (
        <div className="terminalFind" role="search" aria-label="Terminal scrollback" onKeyDownCapture={findKeys}>
          <Search />
          <input
            ref={field}
            aria-label="Find in terminal"
            placeholder="Find in terminal"
            value={query}
            onChange={(event) => {
              const text = event.target.value;
              // Only typing on or deleting back keeps the current match. A new query starts from the newest output: from
              // the old match the addon walks every line above it, cell by cell, before it wraps to a newer one.
              if (!text.startsWith(query) && !query.startsWith(text)) view.current?.clearSelection();
              setQuery(text);
              find(text, true, true);
            }}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
              event.preventDefault();
              event.stopPropagation();
              find(query, event.shiftKey);
            }}
          />
          <span role="status">{query && count}</span>
          <button type="button" className="sq ghost" aria-label="Match case" title="Match case"
            aria-pressed={matchCase} onClick={() => {
              setMatchCase(!matchCase);
              search.current?.clearDecorations();
              find(query, true, true, !matchCase);
            }}>Aa</button>
          <button type="button" className="sq ghost" aria-label="Previous match" title="Previous match (Shift+Enter)"
            disabled={!resultCount} onClick={() => find(query, true)}><ChevronDown className="previousMatch" /></button>
          <button type="button" className="sq ghost" aria-label="Next match" title="Next match (Enter)"
            disabled={!resultCount} onClick={() => find(query)}><ChevronDown /></button>
          <button type="button" className="sq ghost" aria-label="Close find" title="Close find (Esc)"
            onClick={closeFind}><X /></button>
        </div>
      )}
      <div ref={host} className="terminalHost" onKeyDownCapture={findKeys} />
    </>
  );
}
