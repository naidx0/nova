import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { Menu, under, type Point } from "./menu";
import {
  rpc,
  reason,
  type ActionKind,
  type ActionList,
  type ActionRun,
  type Panel,
  type ProjectAction,
  type ProjectScope,
} from "./api";
import {
  CheckCircle,
  Code2,
  Globe,
  Lightning,
  Play,
  Plug,
  RefreshCw,
  Ring,
  ScanSearch,
  Shield,
  Square,
  Terminal,
  X,
} from "./icons";
import { errorTime, notify } from "./message_base";

// One-click project actions: the Actions menu in a thread's header, the runs the engine reports, and the setup a new
// worktree asks for. Each run's output draws in the Terminal tool (action_runs.tsx), which loads with it, not with
// this menu. The engine finds the actions and runs them (`actions.*`); the window only names one.

// What each kind looks like, and the glyphs a project's own action may name (`ICONS` in the engine's actions.rs).
export const kindIcons: Record<ActionKind, React.ComponentType> = {
  setup: Plug,
  dev: Play,
  test: Shield,
  build: Lightning,
  lint: ScanSearch,
  other: Terminal,
};
export const namedIcons: Record<string, React.ComponentType> = {
  play: Play,
  plug: Plug,
  shield: Shield,
  lightning: Lightning,
  search: ScanSearch,
  terminal: Terminal,
  globe: Globe,
  code: Code2,
  refresh: RefreshCw,
};
const kindNames: Record<ActionKind, string> = {
  setup: "Setup",
  dev: "Run",
  test: "Test",
  build: "Build",
  lint: "Check",
  other: "Other",
};
const iconOf = (a: Pick<ProjectAction, "kind"> & { icon?: string | null }) =>
  (a.icon && namedIcons[a.icon]) || kindIcons[a.kind] || Terminal;

// How a run stands, in words and as the one glyph each state has across the app.
export function stateText(run: Pick<ActionRun, "state" | "code">) {
  if (run.state === "failed") return run.code == null ? "Failed" : "Failed, exit " + run.code;
  return { running: "Running", succeeded: "Succeeded", stopped: "Stopped" }[run.state];
}
export function StateGlyph({ run }: { run: Pick<ActionRun, "state"> }) {
  if (run.state === "running") return <Ring />;
  if (run.state === "failed") return <X className="runFailed" />;
  if (run.state === "succeeded") return <CheckCircle className="runDone" />;
  return <Square />;
}

// The runs the engine reported, kept across the window: the menu, the button and the Terminal read the same ones.
export const runs = new Map<number, ActionRun>();
const watchers = new Set<() => void>();
let version = 0;
let listening = false;
export function seen(list: ActionRun[]) {
  for (const r of list) runs.set(r.id, r);
  version++;
  watchers.forEach((w) => w());
}
function watch(changed: () => void) {
  if (!listening) {
    listening = true;
    window.nova.listen(({ topic, payload }) => {
      if (topic === "actions.run" && payload) seen([payload as ActionRun]);
    });
  }
  watchers.add(changed);
  return () => void watchers.delete(changed);
}
// The latest run of each action in `folder`, newest first.
export function latest(all: Iterable<ActionRun>, folder?: string) {
  const by = new Map<string, ActionRun>();
  for (const r of all) if (r.folder === folder && (by.get(r.name)?.id ?? -1) < r.id) by.set(r.name, r);
  return [...by.values()].sort((a, b) => b.id - a.id);
}
export function useRuns(folder?: string) {
  const at = useSyncExternalStore(watch, () => version);
  return useMemo(() => latest(runs.values(), folder), [folder, at]);
}

// The action the shortcut runs: the last one run in this folder, else the project's primary.
const lastKey = (folder: string) => "actions.last:" + folder;
export function pickShortcut(list: ActionList | null, last: string | null) {
  if (!list) return undefined;
  return list.actions.find((a) => a.name === last) ?? list.actions.find((a) => a.name === list.primary);
}
export const isShortcut = (e: Pick<KeyboardEvent, "key" | "shiftKey" | "ctrlKey" | "metaKey" | "altKey">, mac: boolean) =>
  e.shiftKey && !e.altKey && (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && e.key.toLowerCase() === "b";

// Run action `name` in `scope`: a project's own command waits for the person's yes the first time (`ask`), and every
// run opens in the Terminal.
export async function start(scope: ProjectScope, name: string, approve: boolean, open: (p: Panel) => void, folder: string) {
  try {
    const run = await rpc("actions.run", { ...scope, name, approve });
    seen([run]);
    localStorage.setItem(lastKey(folder), name);
    open({ tool: "Terminal", run: run.id });
  } catch (err) {
    failed("Could not run " + name, err);
  }
}
export function failed(what: string, err: unknown) {
  const why = reason(err);
  notify((toast) => toast.error(what, { description: why, duration: errorTime(why) }));
}

// The Actions control in a coding thread's header: every action the project offers, what its last run did, and the
// shortcut for the last one. A project's own command shows in full and runs only once the person says yes.
export function ActionsButton({ scope, open, mac }: { scope: ProjectScope; open: (p: Panel) => void; mac: boolean }) {
  const [list, setList] = useState<ActionList | null>(null);
  const [at, aim] = useState<Point>();
  const [asking, ask] = useState<ProjectAction>();
  const key = JSON.stringify(scope);
  const load = () =>
    rpc("actions.list", scope).then(
      (l) => {
        seen(l.runs);
        setList(l);
        return l;
      },
      () => {
        setList(null);
        return null;
      },
    );
  useEffect(() => {
    setList(null);
    void load();
  }, [key]);
  const ran = useRuns(list?.folder);
  const run = (a: ProjectAction) => {
    aim(undefined);
    if (!list) return;
    if (a.trusted) void start(scope, a.name, false, open, list.folder);
    else ask(a);
  };
  const shortcut = useRef<() => void>(undefined);
  shortcut.current = () => {
    const a = list && pickShortcut(list, localStorage.getItem(lastKey(list.folder)));
    if (a) run(a);
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!isShortcut(e, mac)) return;
      e.preventDefault();
      shortcut.current?.();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [mac]);
  if (!list) return null;
  const running = ran.filter((r) => r.state === "running");
  const failed = !running.length && ran[0]?.state === "failed";
  const keys = mac ? "\u2318\u21e7B" : "Ctrl+Shift+B";
  const now = running.length ? running.map((r) => r.name).join(", ") + " running. " : failed ? ran[0].name + " failed. " : "";
  return (
    <>
      <button className="tb actionsButton" data-trigger aria-expanded={!!at} data-state={running.length ? "running" : failed ? "failed" : undefined}
        title={now + "Project actions (" + keys + " runs the last one)"}
        onClick={(e) => {
          if (at) return aim(undefined);
          aim(under(e.currentTarget));
          void load();
        }}>
        {running.length ? <Ring /> : failed ? <X className="runFailed" /> : <Play />}
        <span>Actions</span>
      </button>
      {at && (
        <Menu label="Project actions" at={at} className="actionsMenu" close={() => aim(undefined)}>
          {list.actions.map((a, i) => {
            const Icon = iconOf(a);
            const last = ran.find((r) => r.name === a.name);
            const head = i === 0 || list.actions[i - 1].kind !== a.kind;
            return (
              <div key={a.name} className="actionRow">
                {head && <div className="menu-h">{kindNames[a.kind]}</div>}
                <button type="button" className="item" title={a.command} onClick={() => run(a)}>
                  <Icon />
                  <span className="itemText">
                    <span className="truncate">{a.name}</span>
                    {a.command !== a.name && <small className="truncate path">{a.command}</small>}
                  </span>
                  {last && (
                    <span className="actionState" data-state={last.state} title={stateText(last)}>
                      <StateGlyph run={last} />
                    </span>
                  )}
                </button>
              </div>
            );
          })}
          {!list.actions.length && (
            <p className="actionsEmpty">No actions found. A project lists its own in .nova/actions.json</p>
          )}
          {list.error && <p className="actionsError" role="alert">{list.error}</p>}
          {!!list.actions.length && (
            <div className="actionsFoot">
              <span>Run the last one again</span>
              <kbd>{keys}</kbd>
            </div>
          )}
        </Menu>
      )}
      {asking && (
        <Approve action={asking} close={() => ask(undefined)}
          run={() => {
            ask(undefined);
            void start(scope, asking.name, true, open, list.folder);
          }} />
      )}
    </>
  );
}

// The first run of a project's own command: it shows in full, and runs only on Run.
export function Approve({ action, run, close }: { action: ProjectAction; run: () => void; close: () => void }) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      close();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  return (
    <div className="mask" onMouseDown={(e) => {
      if (e.target === e.currentTarget) close();
    }}>
      <div className="dialog actionApprove enter" role="dialog" aria-modal="true" aria-label="Run a project command" tabIndex={-1}>
        <h2>Run {action.name}?</h2>
        <p className="muted">This project's {action.source} runs this command on your computer:</p>
        <pre className="actionCommand">{action.command}</pre>
        <p className="muted">Nova asks once. It runs without asking until the project changes the command.</p>
        <div className="bgActions">
          <button type="button" className="sq" onClick={close}>Cancel</button>
          <button type="button" className="sq solid" autoFocus onClick={run}>Run</button>
        </div>
      </div>
    </div>
  );
}

// A new worktree's project asks for its setup and the person has not said yes to that command yet: show it, with a Run.
export function askSetup(p: { thread?: string; name?: string; command?: string }) {
  if (!p.thread || !p.name || !p.command) return;
  const { thread, name, command } = p;
  notify((toast) =>
    toast("Set up the new worktree?", {
      description: command,
      duration: 30000,
      action: {
        label: "Run",
        onClick: () =>
          void rpc("actions.run", { thread, name, approve: true }).then(
            (run) => seen([run]),
            (err) => notify((t) => t.error("Could not run " + name, { description: reason(err), duration: errorTime(reason(err)) })),
          ),
      },
    }),
  );
}
