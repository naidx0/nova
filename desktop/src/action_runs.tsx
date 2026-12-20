import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Terminal as Xterm } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { rpc, reason, type ActionRun, type Panel, type ProjectScope } from "./api";
import { RefreshCw, Square, Terminal } from "./icons";
import Console, { colors, termOptions } from "./terminal";
import { StateGlyph, failed, runs, seen, start, stateText, useRuns } from "./actions";

// A run's output as the engine kept and streams it, read only, with how it stands, Stop and Run again.
export function RunPane({ run, again, theme }: { run: ActionRun; again: () => void; theme: string }) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<Xterm | null>(null);
  useEffect(() => {
    const term = new Xterm(termOptions({ disableStdin: true, convertEol: true, cursorBlink: false }));
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host.current!);
    view.current = term;
    const size = new ResizeObserver(() => {
      if (host.current?.clientWidth) fit.fit();
    });
    size.observe(host.current!);
    // Listen before reading what was kept: a chunk that arrives meanwhile is shown once, after it, by its offset.
    let end = -1;
    const early: { at: number; end: number; data: string }[] = [];
    const off = window.nova.listen(({ topic, payload }) => {
      if (topic !== "actions.output" || payload?.id !== run.id) return;
      if (end < 0) early.push(payload);
      else if (payload.at >= end) {
        term.write(payload.data);
        end = payload.end;
      }
    });
    rpc("actions.output", { run: run.id }).then(
      (kept) => {
        term.write(kept.data);
        end = kept.end;
        for (const c of early) if (c.at >= end) {
          term.write(c.data);
          end = c.end;
        }
      },
      (err) => term.write(reason(err)),
    );
    return () => {
      off();
      size.disconnect();
      term.dispose();
      view.current = null;
    };
  }, [run.id]);
  useEffect(() => {
    if (view.current) view.current.options.theme = colors();
  }, [theme]);
  return (
    <div className="runPane">
      <div className="runHead" data-state={run.state}>
        <StateGlyph run={run} />
        <b className="truncate">{run.name}</b>
        {run.command !== run.name && <code className="truncate" title={run.command}>{run.command}</code>}
        <span className="runState">{stateText(run)}</span>
        {run.state === "running" ? (
          <button type="button" className="sq" onClick={() => void rpc("actions.stop", { run: run.id }).catch((err) => failed("Could not stop " + run.name, err))}>
            <Square />
            Stop
          </button>
        ) : (
          <button type="button" className="sq" onClick={again}>
            <RefreshCw />
            Run again
          </button>
        )}
      </div>
      <div ref={host} className="terminalHost" />
    </div>
  );
}

// The Terminal tool: the person's shell, and beside it a tab for the latest run of each action in this folder. The
// shell stays open behind a run's output.
type TerminalProps = {
  scope: ProjectScope & { session?: boolean };
  theme: string;
  run?: number;
  open: (p: Panel) => void;
};
export function TerminalTool(props: TerminalProps) {
  return <ProjectTerminal key={JSON.stringify(props.scope)} {...props} />;
}

function ProjectTerminal({ scope, theme, run, open }: TerminalProps) {
  const [folder, setFolder] = useState<string>();
  // Terminal is also available without the header's Actions control.
  const active = useRef(false);
  useLayoutEffect(() => {
    active.current = true;
    return () => { active.current = false; };
  }, []);
  const showRun = (panel: Panel) => {
    if (active.current) open(panel);
  };
  const [pick, choose] = useState<number | "shell">(run ?? "shell");
  useEffect(() => {
    if (scope.session || folder) return;
    let live = true;
    rpc("actions.list", scope).then(
      (l) => {
        if (!live) return;
        seen(l.runs);
        setFolder(l.folder);
      },
      () => live && setFolder(undefined),
    );
    return () => {
      live = false;
    };
  }, [run, folder]);
  useEffect(() => {
    if (run !== undefined) choose(run);
  }, [run]);
  // The project picker can change while Terminal stays open. Never rerun a name in another folder.
  const all = useRuns(folder);
  const selected = pick === "shell" ? undefined : runs.get(pick);
  const shown = folder && selected?.folder === folder ? selected : undefined;
  // A run started again takes its action's tab.
  const tabs = shown && !all.some((r) => r.id === shown.id) ? [shown, ...all.filter((r) => r.name !== shown.name)] : all;
  if (scope.session) return <Console scope={scope} theme={theme} />;
  return (
    <>
      {tabs.length > 0 && (
        <div className="runTabs" role="tablist" aria-label="Terminal and actions">
          <button type="button" role="tab" aria-selected={!shown} onClick={() => choose("shell")}>
            <Terminal />
            <span>Shell</span>
          </button>
          {tabs.map((r) => (
            <button key={r.id} type="button" role="tab" aria-selected={pick === r.id} title={r.command + ": " + stateText(r)}
              data-state={r.state} onClick={() => choose(r.id)}>
              <StateGlyph run={r} />
              <span className="truncate">{r.name}</span>
            </button>
          ))}
        </div>
      )}
      <div className="shellPane" hidden={!!shown}>
        <Console scope={scope} theme={theme} />
      </div>
      {shown && <RunPane key={shown.id} run={shown} theme={theme} again={() => void start(scope, shown.name, showRun, shown.folder)} />}
    </>
  );
}

