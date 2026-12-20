import { useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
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
import { notice } from "./message_base";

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
const KEEP_RUNS = 16;
export function seen(list: ActionRun[]) {
  for (const r of list) runs.set(r.id, r);
  // As the engine keeps them: a run a later run of its action replaced goes first, then the oldest that ended.
  while (runs.size > KEEP_RUNS) {
    const all = [...runs.values()].sort((a, b) => a.id - b.id);
    const replaced = (r: ActionRun) => all.some((n) => n.id > r.id && n.folder === r.folder && n.name === r.name);
    const gone = all.find((r) => r.state !== "running" && replaced(r)) ?? all.find((r) => r.state !== "running");
    if (!gone) break;
    runs.delete(gone.id);
  }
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

// A project's own command the person has not said yes to, as the engine answered it: what the Approve dialog shows.
export type Asking = { scope: ProjectScope; folder: string; action: ProjectAction };
// Who shows the Approve dialog: the header's Actions control while it is there.
let asker: ((a: Asking) => void) | undefined;
export function askWith(show: (a: Asking) => void) {
  asker = show;
  return () => {
    if (asker === show) asker = undefined;
  };
}
function asked(a: Asking) {
  if (asker) asker(a);
  else failed("Could not run " + a.action.name, a.action.name + " needs your yes first: run it from Actions");
}

// Run action `name` in `scope`, and open it in the Terminal. `shown` is the command the person said yes to: the engine
// runs nothing when the project's command is anything else, and answers with what to ask instead.
export async function start(scope: ProjectScope, name: string, open: (p: Panel) => void, folder: string, shown?: string) {
  // A run belongs to the project that started it. Only that visit may open its terminal or ask again.
  const owner = asker;
  try {
    const answer = await rpc("actions.run", { ...scope, name, ...(shown === undefined ? {} : { approve: true, command: shown }) });
    if ("approve" in answer) {
      if (owner === asker) asked({ scope, folder, action: answer.approve });
      return;
    }
    seen([answer]);
    localStorage.setItem(lastKey(folder), name);
    if (owner === asker) open({ tool: "Terminal", run: answer.id });
  } catch (err) {
    failed("Could not run " + name, err);
  }
}
export function failed(what: string, err: unknown) {
  notice.background("fail", [what, reason(err)].filter(Boolean).join(": "));
}

// The Actions control in a coding thread's header: every action the project offers, what its last run did, and the
// shortcut for the last one. A project's own command shows in full and runs only once the person says yes.
type ActionsProps = { scope: ProjectScope; open: (p: Panel) => void; mac: boolean };
export function ActionsButton(props: ActionsProps) {
  return <ProjectActions key={JSON.stringify(props.scope)} {...props} />;
}

function ProjectActions({ scope, open, mac }: ActionsProps) {
  const [list, setList] = useState<ActionList | null>(null);
  const [at, aim] = useState<Point>();
  const [asking, ask] = useState<Asking>();
  const request = useRef(0);
  const load = async () => {
    const id = ++request.current;
    try {
      const next = await rpc("actions.list", scope);
      if (id !== request.current) return;
      seen(next.runs);
      setList(next);
    } catch {
      if (id === request.current) setList(null);
    }
  };
  useLayoutEffect(() => {
    const off = askWith(ask);
    void load();
    return () => {
      request.current++;
      off();
    };
  }, []);
  const ran = useRuns(list?.folder);
  const run = (a: ProjectAction) => {
    aim(undefined);
    if (!list) return;
    if (a.trusted) void start(scope, a.name, open, list.folder);
    else ask({ scope, folder: list.folder, action: a });
  };
  const shortcut = useRef<() => void>(undefined);
  shortcut.current = () => {
    const a = list && pickShortcut(list, localStorage.getItem(lastKey(list.folder)));
    if (a) run(a);
  };
  useLayoutEffect(() => {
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
        <Approve action={asking.action} close={() => ask(undefined)}
          run={() => {
            ask(undefined);
            void start(asking.scope, asking.action.name, open, asking.folder, asking.action.command);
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

// A new worktree's project asks for its setup and the person has not said yes to that command yet: a notice that
// needs them. Its Open only reads what the action runs now (`actions.list`) and shows it in the Approve dialog, the
// command in full; nothing runs until the dialog's Run, even a command trusted since.
export function askSetup(p: { thread?: string; folder?: string; name?: string; command?: string }) {
  if (!p.thread || !p.folder || !p.name || !p.command) return;
  const { thread, folder, name } = p;
  notice.needsYou("needs-you", "Set up the new worktree?", () => {
    // Open can come from another project. Only that visit may show the reply.
    const owner = asker;
    void rpc("actions.list", { thread }).then(
      (list) => {
        if (owner !== asker) return;
        const action = list.actions.find((a) => a.name === name);
        if (action) asked({ scope: { thread }, folder, action });
        else failed("Could not find " + name, "The project no longer offers it.");
      },
      (err) => failed("Could not read " + name, err),
    );
  });
}
