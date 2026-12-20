import { useId, useState } from "react";
import {
  reason,
  rpc,
  useQuery,
  type Home,
  type Pilot,
  type Routine,
  type RoutineRow,
  type RoutineRun,
  type RoutineTemplate,
} from "./api";
import { ActionDialog, Segments, Toggle } from "./pages";
import { Bot } from "./roster";
import { ChevronDown, ChevronRight, Play, Plus, Ring, Shield } from "./icons";
import "./routines.css";

const DAY = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const SHORT = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
// The chips run Monday first, as a week is read.
const WEEK = [1, 2, 3, 4, 5, 6, 0];
// The events a routine wakes on (`teammates::ROUTINE_EVENTS`): the chip's words, then the list's.
export const EVENTS: [string, string, string][] = [
  ["ci_failed", "Checks fail", "When a pull request's checks fail"],
  ["pr_opened", "A pull request opens", "When a pull request opens"],
  ["thread_done", "A thread finishes", "When a thread finishes"],
  ["new_email", "An email arrives", "When an email arrives"],
  ["error_spike", "Errors spike", "When errors spike"],
  ["app_start", "Nova starts", "When Nova starts"],
];
const EVERY: [number, string][] = [
  [15, "15 min"],
  [60, "Hourly"],
  [240, "Every 4 hours"],
];

const listed = (words: string[]) =>
  words.length < 2 ? words.join("") : words.slice(0, -1).join(", ") + " and " + words.at(-1);

/** The city of an IANA zone, as people say it: "America/New_York" is "New York". */
export const city = (tz: string) => tz.split("/").at(-1)!.replaceAll("_", " ");

const everyWords = (m: number) =>
  m === 60 ? "Every hour" : m % 60 === 0 ? "Every " + m / 60 + " hours" : "Every " + m + " minutes";

/** When a routine runs, in plain words: "Every weekday at 09:00", "Every 15 minutes", "When a pull request's checks fail". */
export function whenWords(r: Routine): string {
  if (r.at) {
    const days = [...new Set(r.at.weekdays || [])].sort();
    const key = days.join();
    const on =
      days.length === 0 || days.length === 7
        ? "Every day"
        : key === "1,2,3,4,5"
          ? "Every weekday"
          : key === "0,6"
            ? "Weekends"
            : days.length === 1
              ? DAY[days[0]] + "s"
              : listed(WEEK.filter((d) => days.includes(d)).map((d) => SHORT[d]));
    return on + " at " + r.at.time + (r.at.tz ? ", " + city(r.at.tz) + " time" : "");
  }
  const event = EVENTS.find(([k]) => k === r.on)?.[2];
  if (r.every_minutes) return everyWords(r.every_minutes) + (event ? ", and " + event[0].toLowerCase() + event.slice(1) : "");
  return event || "Not set";
}

const pad = (n: number) => String(n).padStart(2, "0");
const clock = (d: Date) => pad(d.getHours()) + ":" + pad(d.getMinutes());
const dayOf = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

// A zone this computer's Intl does not know reads on this computer's clock rather than throwing.
function known(tz?: string) {
  if (!tz) return undefined;
  try {
    new Intl.DateTimeFormat("en-US", { timeZone: tz });
    return tz;
  } catch {
    return undefined;
  }
}

function wall(at: number, tz?: string) {
  const zone = { timeZone: known(tz) };
  const p = Object.fromEntries(
    new Intl.DateTimeFormat("en-US", { ...zone, year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23", weekday: "short" })
      .formatToParts(at)
      .map((x) => [x.type, x.value]),
  );
  return {
    day: Date.UTC(+p.year, +p.month - 1, +p.day) / 86400000,
    clock: p.hour + ":" + p.minute,
    weekday: p.weekday,
    date: new Intl.DateTimeFormat("en-US", { ...zone, month: "short", day: "numeric" }).format(at),
  };
}

/** When a routine runs next, on its zone's clock (this computer's when it has none): "Now", "In 12 min", "Today 15:00",
 * "Tomorrow 09:00", "Mon 09:00". */
export function nextWords(at: number | null | undefined, now = Date.now(), tz?: string): string {
  if (at == null) return "";
  const minutes = Math.ceil((at - now) / 60000);
  if (minutes <= 0) return "Now";
  if (minutes < 60) return "In " + minutes + " min";
  const d = wall(at, tz);
  const days = d.day - wall(now, tz).day;
  if (days === 0) return "Today " + d.clock;
  if (days === 1) return "Tomorrow " + d.clock;
  if (days < 7) return d.weekday + " " + d.clock;
  return d.date + " " + d.clock;
}

/** When a run started, on this computer's clock: "Today 09:00", "Yesterday 09:00", "Mon 09:00", "Dec 12 09:00". */
export function ranWords(at: number, now = Date.now()): string {
  const d = new Date(at);
  const days = Math.round((dayOf(new Date(now)) - dayOf(d)) / 86400000);
  if (days <= 0) return "Today " + clock(d);
  if (days === 1) return "Yesterday " + clock(d);
  if (days < 7) return SHORT[d.getDay()] + " " + clock(d);
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric" }) + " " + clock(d);
}

/** How long ago, in one unit: "just now", "12m ago", "3h ago", "2d ago". */
export function agoWords(at: number, now = Date.now()): string {
  const s = Math.max(0, (now - at) / 1000);
  return s < 60
    ? "just now"
    : (s < 3600 ? Math.floor(s / 60) + "m" : s < 86400 ? Math.floor(s / 3600) + "h" : Math.floor(s / 86400) + "d") + " ago";
}

/** How long a run took: "40s", "3m", "1h 5m"; nothing while it runs. */
export function took(run: RoutineRun): string {
  if (!run.ended_at) return "";
  const s = Math.max(0, Math.round((run.ended_at - run.started_at) / 1000));
  if (s < 60) return s + "s";
  const m = Math.round(s / 60);
  return m < 60 ? m + "m" : Math.floor(m / 60) + "h" + (m % 60 ? " " + (m % 60) + "m" : "");
}

export function triggerWords(trigger: string): string {
  const event = EVENTS.find(([k]) => k === trigger)?.[1];
  return (
    event ||
    { every: "On time", late: "Late, after sleep", manual: "Run now", resume: "After your answer" }[trigger] ||
    trigger
  );
}

export type State = { kind: "NeedsYou" | "Working" | "Done" | "Failed" | "Quiet"; words: string; thread?: number | null; at?: number };

/** Where a routine stands: a question waiting on the person first, then its newest run that did something (a skip while
 * a run is going says nothing new), else that it has not run. */
export function stateOf(row: Pick<RoutineRow, "runs" | "needs_you">): State {
  if (row.needs_you) return { kind: "NeedsYou", words: "Needs you", thread: row.needs_you.thread_id };
  const run = row.runs.find((r) => r.status !== "skipped") || row.runs[0];
  if (!run) return { kind: "Quiet", words: "Not run yet" };
  const at = run.ended_at || run.started_at;
  const kind = (
    { running: "Working", done: "Done", failed: "Failed" } as Record<string, State["kind"]>
  )[run.status] || "Quiet";
  const words = { running: "Running", done: "Done", failed: "Failed", skipped: "Skipped", missed: "Missed" }[run.status] || run.status;
  return { kind, words, thread: run.thread_id, at };
}

export type Draft = {
  name: string;
  pilot: string;
  prompt: string;
  project: string;
  when: "at" | "every" | "on";
  time: string;
  days: number[];
  tz: string;
  minutes: number;
  event: string;
  missed: "run" | "skip";
  access: "read" | "work";
  enabled: boolean;
};

/** The editor's fields for `r` (a new routine when absent): it only looks unless it says it may make changes, as the
 * store reads it, and a missed slot runs once on wake. Only a new routine (a template too) starts in `project`; a
 * `saved` one with no folder keeps its Pilot's own. */
export function draftOf(r: Routine | undefined, pilot: string, project: string, saved = false): Draft {
  return {
    name: r?.name || "",
    pilot,
    prompt: r?.prompt || "",
    project: r?.project ?? (saved ? "" : project),
    when: r?.at ? "at" : r?.on && !r.every_minutes ? "on" : r?.every_minutes ? "every" : "at",
    time: r?.at?.time || "09:00",
    days: r?.at ? (r.at.weekdays?.length ? r.at.weekdays : [0, 1, 2, 3, 4, 5, 6]) : [1, 2, 3, 4, 5],
    tz: r?.at?.tz || "",
    minutes: r?.every_minutes || 60,
    event: r?.on || "ci_failed",
    missed: r?.missed || "run",
    access: r?.access === "work" ? "work" : "read",
    enabled: r?.enabled ?? true,
  };
}

/** The routine the editor saves: one clock (a time of day on some days, or an interval) or one event. */
export function routineOf(d: Draft): Routine {
  const base: Routine = {
    enabled: d.enabled,
    prompt: d.prompt.trim(),
    access: d.access,
    ...(d.name.trim() ? { name: d.name.trim() } : {}),
    ...(d.project ? { project: d.project } : {}),
    ...(d.when === "on" ? {} : { missed: d.missed }),
  };
  if (d.when === "on") return { ...base, on: d.event };
  if (d.when === "every") return { ...base, every_minutes: Math.max(5, Math.round(d.minutes) || 60) };
  const days = [...new Set(d.days)].sort();
  return { ...base, at: { time: d.time, weekdays: days.length === 7 ? [] : days, ...(d.tz ? { tz: d.tz } : {}) } };
}

const machineZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone || "";
const zones = (): string[] => (Intl as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf?.("timeZone") || [];

type Data = { pilots: Pilot[]; rows: RoutineRow[]; templates: RoutineTemplate[]; state: { hold_hours?: number } };
const useRoutines = (rev: number) => useQuery<Data>("routines", {}, rev);

function TemplateCard({ t, pick }: { t: RoutineTemplate; pick: () => void }) {
  return (
    <button type="button" className="templateCard" onClick={pick}>
      <b>{t.name}</b>
      <small>{whenWords(t.routine)}</small>
      <span>{t.blurb}</span>
    </button>
  );
}

function StateTag({ state, go }: { state: State; go: (page: string, id?: string) => void }) {
  const body = (
    <>
      {state.kind === "Working" && <Ring />}
      <b>{state.words}</b>
      {state.at && state.kind !== "Working" ? <small>{agoWords(state.at)}</small> : null}
    </>
  );
  return state.thread ? (
    <button
      type="button"
      className={"routineState " + state.kind}
      title="Open this run's thread"
      onClick={() => go("Thread", String(state.thread))}
    >
      {body}
    </button>
  ) : (
    <span className={"routineState " + state.kind}>{body}</span>
  );
}

const FAILED_START = "This run failed to start.";

function historyNote(run: RoutineRun) {
  if (run.status !== "failed") return run.note;
  return run.thread_id ? "This run failed. Open the thread for details." : FAILED_START;
}

function History({ runs, go }: { runs: RoutineRun[]; go: (page: string, id?: string) => void }) {
  if (!runs.length) return <p className="routineHistory muted">No runs yet.</p>;
  return (
    <ol className="routineHistory" aria-label="Run history">
      {runs.map((run) => {
        const state = stateOf({ runs: [run], needs_you: null });
        const at = new Date(run.started_at);
        return (
          <li key={run.id}>
            <time dateTime={at.toISOString()} title={at.toLocaleString()}>
              {ranWords(run.started_at)}
            </time>
            <span className="muted">{triggerWords(run.trigger)}</span>
            <span className={"routineState " + state.kind}>
              <b>{run.status === "skipped" ? "Skipped" : state.words}</b>
            </span>
            <span className="muted tabular-nums">{took(run)}</span>
            <span className="routineNote">{historyNote(run)}</span>
            {run.thread_id ? (
              <button type="button" className="sq row" onClick={() => go("Thread", String(run.thread_id))}>
                Open
              </button>
            ) : (
              <span />
            )}
          </li>
        );
      })}
    </ol>
  );
}

export function RoutineItem({
  row,
  open,
  toggle,
  edit,
  refresh,
  go,
  now,
}: {
  row: RoutineRow;
  open: boolean;
  toggle: () => void;
  edit: () => void;
  refresh: () => void;
  go: (page: string, id?: string) => void;
  now: number;
}) {
  const [error, fail] = useState("");
  const act = (p: Promise<unknown>) =>
    p.then(
      () => (fail(""), refresh()),
      (e) => fail(reason(e)),
    );
  const r = row.routine;
  const state = stateOf(row);
  const last = row.runs.find((x) => x.status !== "skipped");
  const runReasonId = useId();
  const runReason =
    !r.enabled ? "Turn it on to run it."
    : last?.status === "running" ? "This routine is already running."
    : row.pilot_local === false ? "Move this Pilot to this computer to use Run now."
    : "";
  const failedStart = last?.status === "failed" && !last.thread_id;
  const waiting = row.waiting_for && {
    answer: "After your reply",
    run: "After this run",
    activity: "Paused for inactivity",
  }[row.waiting_for];
  const next = r.enabled ? nextWords(row.next_at, now, row.tz) : "";
  const ask = row.needs_you;
  // A question that asks for a choice is answered in its thread: Allow would send it an empty answer.
  const answer = ask?.live && ask.answer_in_thread && !!ask.thread_id;
  return (
    <div className="routineItem" data-off={!r.enabled || undefined}>
      <div className="routineRow">
        <button
          type="button"
          className="routineOpen"
          aria-expanded={open}
          aria-label={(open ? "Hide" : "Show") + " runs of " + row.title}
          onClick={toggle}
        >
          {open ? <ChevronDown /> : <ChevronRight />}
          <Bot id={row.id} size={28} />
          <span className="routineMain">
            <b>{row.title}</b>
            <span className="routineMeta">
              <span>{row.pilot}</span>
              <span>{whenWords(r)}</span>
              {row.looks && <span>Only looks</span>}
            </span>
          </span>
        </button>
        <span className="routineNext" title={row.next_at ? new Date(row.next_at).toLocaleString() : undefined}>
          {!r.enabled ? (
            "Off"
          ) : waiting ? (
            waiting
          ) : next ? (
            <>
              <small>Next</small> {next}
            </>
          ) : r.on ? (
            "On its event"
          ) : (
            ""
          )}
        </span>
        <StateTag state={state} go={go} />
        <span className="routineActions">
          <button
            type="button"
            className="sq row"
            aria-disabled={!!runReason}
            aria-describedby={runReason ? runReasonId : undefined}
            onClick={() => {
              if (!runReason) act(rpc("routine_run_now", { id: row.id }));
            }}
          >
            <Play />
            Run now
          </button>
          <button type="button" className="sq row" onClick={edit}>
            Edit
          </button>
          <Toggle
            name={row.title + " on"}
            checked={r.enabled}
            change={() => act(rpc("routine.toggle", { id: row.id, enabled: !r.enabled }))}
          />
        </span>
      </div>
      {runReason && <p id={runReasonId} className="muted routineNotice">{runReason}</p>}
      {r.notice && <p className="muted routineNotice">{r.notice}</p>}
      {failedStart && !error && !open && <p className="routineError">{FAILED_START}</p>}
      {ask && (
        <div className="routineAsk" role="group" aria-label="Waits for you">
          <span>
            <b>Waits for you:</b> {ask.label}
            {!ask.can_allow && !answer && ask.allow_unavailable_reason && (
              <span className="routineReason">{ask.allow_unavailable_reason}</span>
            )}
          </span>
          {answer ? (
            <button
              type="button"
              className="sq row solid"
              title={ask.allow_unavailable_reason || undefined}
              onClick={() => go("Thread", String(ask.thread_id))}
            >
              Answer
            </button>
          ) : ask.can_allow && (
            <button
              type="button"
              className="sq row"
              onClick={() => act(rpc("routine_approval_answer", { id: ask.id, allow: true }))}
            >
              Allow
            </button>
          )}
          <button
            type="button"
            className="sq row"
            onClick={() => act(rpc("routine_approval_answer", { id: ask.id, allow: false }))}
          >
            Decline
          </button>
          {ask.thread_id && !answer && (
            <button type="button" className="sq row" onClick={() => go("Thread", String(ask.thread_id))}>
              Open
            </button>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="routineError">
          {error}
        </p>
      )}
      {open && <History runs={row.runs} go={go} />}
    </div>
  );
}

type PageProps = {
  home: Home;
  rev: number;
  refresh: () => void;
  go: (page: string, id?: string) => void;
  form: (s: string) => void;
  project?: string;
};

export function RoutinesPage({ home, rev, refresh, go, form, project }: PageProps) {
  const { data, error } = useRoutines(rev);
  const [filter, setFilter] = useState("All");
  const [open, setOpen] = useState("");
  const [editing, setEditing] = useState<{ pilot?: string; template?: RoutineTemplate }>();
  const free = (data?.pilots || home.pilots).filter((p) => !p.routine);
  const rows = (data?.rows || []).filter(
    (r) =>
      filter === "All" ||
      (filter === "Needs you" ? !!r.needs_you : r.routine.enabled === (filter === "On")),
  );
  const add = (template?: RoutineTemplate) => (free.length ? setEditing({ template }) : form("Create Pilot"));
  return (
    <div className="routines">
      <div className="line">
        <h2>Routines</h2>
        {data && (
          <button type="button" className="sq solid" onClick={() => add()}>
            <Plus />
            {free.length ? "New routine" : "New Pilot"}
          </button>
        )}
      </div>
      <p className="muted routineLead">
        Pilots run these on their own while the app is open on this computer. A question a run asks waits for you here.
        {data && !free.length && " Each Pilot runs one routine, so another routine needs a new Pilot."}
      </p>
      {error && (
        <div className="flex items-center gap-3">
          <p role="alert" className="red">Couldn’t load routines.</p>
          <button type="button" className="sq row" onClick={refresh}>Try again</button>
        </div>
      )}
      {!data && !error && (
        <p role="status" className="muted routineLoading"><Ring /> Loading routines…</p>
      )}
      {!!data?.rows.length && (
        <Segments name="Show" value={filter} onChange={setFilter} options={["All", "On", "Off", "Needs you"]} />
      )}
      {data && !data.rows.length && (
        <section className="routineStart" aria-label="Start from a template">
          <h3>Start from a template</h3>
          <div className="templateGrid">
            {data.templates.map((t) => (
              <TemplateCard key={t.id} t={t} pick={() => add(t)} />
            ))}
          </div>
          {!free.length && <p className="muted">Each Pilot runs one routine. Make a Pilot first.</p>}
        </section>
      )}
      {!!data?.rows.length && !rows.length && (
        <p className="mt-4 muted">
          {filter === "Off" ? "No routines are off." : filter === "On" ? "No routines are on." : "No routines need you."}
        </p>
      )}
      {!!rows.length && (
        <div className="group routineList">
          {rows.map((row) => (
            <RoutineItem
              key={row.id}
              row={row}
              now={Date.now()}
              open={open === row.id}
              toggle={() => setOpen(open === row.id ? "" : row.id)}
              edit={() => setEditing({ pilot: row.id })}
              refresh={refresh}
              go={go}
            />
          ))}
        </div>
      )}
      {editing && (
        <RoutineEditor
          edit={editing.pilot ? "Edit routine" : "Add routine"}
          home={home}
          project={project}
          refresh={refresh}
          form={() => setEditing(undefined)}
          pilot={(data?.pilots || home.pilots).find((p) => p.id === editing.pilot)}
          template={editing.template}
        />
      )}
    </div>
  );
}

export function PilotRoutine({ pilot, edit, refresh }: { pilot: Pilot; edit: (action: string) => void; refresh: () => void }) {
  const r = pilot.routine as Routine | undefined;
  if (!r)
    return (
      <button type="button" className="pill" onClick={() => edit("Add routine")}>
        <Plus />
        Add routine
      </button>
    );
  return (
    <div className="line toolRow py-3">
      <div className="routineMain flex-1">
        <b>{r.name || r.prompt.split("\n")[0]}</b>
        <small className="muted routineMeta">
          <span>{whenWords(r)}</span>
          {!r.enabled && <span>Off</span>}
        </small>
      </div>
      <span className="flex items-center gap-2 shrink-0">
        <button type="button" className="sq row" onClick={() => edit("Edit routine")}>
          Edit
        </button>
        <Toggle
          name={pilot.name + " routine"}
          checked={r.enabled}
          change={() => rpc("routine.toggle", { id: pilot.id, enabled: !r.enabled }).then(refresh)}
        />
      </span>
    </div>
  );
}

type EditorProps = {
  edit: string;
  home: Home;
  project?: string;
  refresh: () => void;
  form: (s: string) => void;
  pilot?: Pilot;
  template?: RoutineTemplate;
};

export function RoutineEditor({ edit, home, project, refresh, form, pilot, template }: EditorProps) {
  const adding = edit === "Add routine";
  const { data } = useRoutines(0);
  const templates = data?.templates || [];
  const pilots = data?.pilots || home.pilots;
  const available = pilots.filter((p) => !p.routine);
  const existing = adding ? undefined : (pilot?.routine as Routine | undefined);
  const [picked, pick] = useState(template?.id || "");
  const [d, setDraft] = useState<Draft>(() =>
    draftOf(existing || template?.routine, pilot?.id || available[0]?.id || "", project || "", !!existing),
  );
  const hold = data?.state?.hold_hours || 4;
  const [showPromptError, setShowPromptError] = useState(false);
  const promptError = d.prompt.trim() ? "" : "Say what it should do each time.";
  const [removing, setRemoving] = useState(edit === "Remove routine");
  const set = (patch: Partial<Draft>) => setDraft((was) => ({ ...was, ...patch }));
  const owner = pilots.find((p) => p.id === d.pilot);
  const accessReasonId = useId();
  // A Read only Pilot's routine only looks, whatever it asks for; the draft keeps its own choice.
  const readsOnly = owner?.permission === "read_only" || !!data?.rows.find((r) => r.id === d.pilot)?.pilot_reads_only;
  const here = machineZone();
  const folders = home.projects.map((p) => p.path);
  if (d.project && !folders.includes(d.project)) folders.push(d.project);
  if (removing)
    return (
      <ActionDialog
        title="Remove routine"
        close={() => form("")}
        confirm="Remove"
        solid
        tone="danger"
        submit={async () => {
          await rpc("routine", { id: d.pilot, routine: null });
          refresh();
        }}
      >
        <p>
          {owner?.name} stops running “{existing?.name || existing?.prompt}”. Its threads and run history stay.
        </p>
      </ActionDialog>
    );
  const useTemplate = (t?: RoutineTemplate) => {
    pick(t?.id || "blank");
    setDraft((was) => ({ ...draftOf(t?.routine, was.pilot, was.project) }));
  };
  return (
    <ActionDialog
      title={adding ? "New routine" : "Edit routine"}
      close={() => form("")}
      confirm={adding ? "Create routine" : "Save"}
      solid
      className="routineSheet"
      disabled={!d.pilot || (adding && !available.some((p) => p.id === d.pilot))}
      submit={async () => {
        await rpc("routine", { id: d.pilot, routine: routineOf(d) });
        refresh();
      }}
    >
      {adding && !!templates.length && (
        <fieldset className="sheetStep">
          <legend>Start from</legend>
          <div className="chips" role="group" aria-label="Templates">
            {templates.map((t) => (
              <button key={t.id} type="button" title={t.blurb} aria-pressed={picked === t.id} onClick={() => useTemplate(t)}>
                {t.name}
              </button>
            ))}
            <button type="button" aria-pressed={picked === "blank"} onClick={() => useTemplate()}>
              Blank
            </button>
          </div>
        </fieldset>
      )}
      <fieldset className="sheetStep">
        <legend>Name</legend>
        <input
          aria-label="Name"
          maxLength={60}
          placeholder="Review pull requests"
          value={d.name}
          onChange={(e) => set({ name: e.target.value })}
        />
      </fieldset>
      <fieldset className="sheetStep">
        <legend>Who runs it</legend>
        {adding ? (
          available.length ? (
            <div className="pickRow" role="radiogroup" aria-label="Pilot">
              {available.map((p) => (
                <button
                  type="button"
                  key={p.id}
                  role="radio"
                  aria-checked={p.id === d.pilot}
                  onClick={() => set({ pilot: p.id })}
                >
                  <Bot id={p.id} size={20} />
                  {p.name}
                </button>
              ))}
            </div>
          ) : (
            <p className="muted">Each Pilot runs one routine, and every Pilot has one. Make a Pilot first.</p>
          )
        ) : (
          <p className="pickedPilot">
            {owner && <Bot id={owner.id} size={20} />}
            {owner?.name}
          </p>
        )}
      </fieldset>
      <fieldset className="sheetStep">
        <legend>What it does each time</legend>
        <textarea
          required
          rows={4}
          maxLength={4000}
          aria-label="Instructions"
          aria-describedby="routine-instructions-error"
          aria-invalid={showPromptError && !!promptError}
          ref={(field) => field?.setCustomValidity(promptError)}
          onInvalid={(e) => {
            e.preventDefault();
            setShowPromptError(true);
            e.currentTarget.focus();
          }}
          placeholder="Check open pull requests and summarise what needs review"
          value={d.prompt}
          onChange={(e) => set({ prompt: e.target.value })}
        />
        <small id="routine-instructions-error" role="alert" className="red" hidden={!showPromptError || !promptError}>
          {showPromptError && promptError}
        </small>
      </fieldset>
      <fieldset className="sheetStep">
        <legend>Where it works</legend>
        <select aria-label="Folder" value={d.project} onChange={(e) => set({ project: e.target.value })}>
          <option value="">Its Pilot's own folder</option>
          {folders.map((f) => (
            <option key={f} value={f}>
              {home.projects.find((p) => p.path === f)?.name || f}
            </option>
          ))}
        </select>
      </fieldset>
      <fieldset className="sheetStep">
        <legend>When it runs</legend>
        <div className="segs" role="group" aria-label="Trigger">
          {(
            [
              ["at", "At a time"],
              ["every", "Repeating"],
              ["on", "On an event"],
            ] as const
          ).map(([k, name]) => (
            <button key={k} type="button" aria-pressed={d.when === k} onClick={() => set({ when: k })}>
              {name}
            </button>
          ))}
        </div>
        {d.when === "at" && (
          <>
            <div className="chips" role="group" aria-label="Days">
              {WEEK.map((day) => (
                <button
                  key={day}
                  type="button"
                  aria-pressed={d.days.includes(day)}
                  aria-label={DAY[day]}
                  onClick={() =>
                    set({
                      days: d.days.includes(day)
                        ? d.days.length > 1
                          ? d.days.filter((x) => x !== day)
                          : d.days
                        : [...d.days, day],
                    })
                  }
                >
                  {SHORT[day]}
                </button>
              ))}
            </div>
            <div className="chips">
              <input
                type="time"
                aria-label="Time of day"
                required
                value={d.time}
                onChange={(e) => set({ time: e.target.value })}
              />
              <select aria-label="Time zone" className="zonePick" value={d.tz} onChange={(e) => set({ tz: e.target.value })}>
                <option value="">This computer's time{here ? " (" + city(here) + ")" : ""}</option>
                {zones()
                  .filter((z) => z !== here)
                  .map((z) => (
                    <option key={z} value={z}>
                      {z.replaceAll("_", " ")}
                    </option>
                  ))}
              </select>
            </div>
          </>
        )}
        {d.when === "every" && (
          <div className="chips" role="group" aria-label="Interval">
            {EVERY.map(([m, name]) => (
              <button key={m} type="button" aria-pressed={d.minutes === m} onClick={() => set({ minutes: m })}>
                {name}
              </button>
            ))}
            <label className="chipInput" data-on={!EVERY.some(([m]) => m === d.minutes) || undefined}>
              Every
              <input
                type="number"
                min={5}
                aria-label="Minutes between runs"
                value={d.minutes}
                onChange={(e) => set({ minutes: Number(e.target.value) })}
              />
              min
            </label>
          </div>
        )}
        {d.when === "on" && (
          <div className="chips" role="radiogroup" aria-label="Event">
            {EVENTS.map(([k, name]) => (
              <button key={k} type="button" role="radio" aria-checked={d.event === k} onClick={() => set({ event: k })}>
                {name}
              </button>
            ))}
          </div>
        )}
        <small className="muted">
          {whenWords(routineOf(d))}
          {d.when === "on" ? ", at most every 5 minutes." : "."}
        </small>
      </fieldset>
      {d.when !== "on" && (
        <fieldset className="sheetStep">
          <legend>If the computer was asleep</legend>
          <div className="segs" role="group" aria-label="Missed runs">
            <button type="button" aria-pressed={d.missed === "run"} onClick={() => set({ missed: "run" })}>
              Run once when it wakes
            </button>
            <button type="button" aria-pressed={d.missed === "skip"} onClick={() => set({ missed: "skip" })}>
              Skip it
            </button>
          </div>
          <small className="muted">
            {d.missed === "run"
              ? "However many runs it missed, it runs once when the app is back, and its history says it ran late."
              : "A missed run is not made up. Its history says it was missed, and the next one runs on time."}
          </small>
        </fieldset>
      )}
      <fieldset className="sheetStep">
        <legend>With nobody watching</legend>
        <div className="segs" role="group" aria-label="Access">
          <button type="button" aria-pressed={readsOnly || d.access === "read"} onClick={() => set({ access: "read" })}>
            Only look
          </button>
          <button
            type="button"
            aria-pressed={!readsOnly && d.access === "work"}
            aria-disabled={readsOnly}
            aria-describedby={readsOnly ? accessReasonId : undefined}
            onClick={() => {
              if (!readsOnly) set({ access: "work" });
            }}
          >
            Can make changes{readsOnly && <Shield />}
          </button>
        </div>
        <small className="muted">
          {readsOnly
            ? <span id={accessReasonId}>{owner?.name || "Its Pilot"} is Read only, so its routine only looks.</span>
            : d.access === "read"
            ? "It reads and reports, and changes nothing."
            : "It works with " + (owner?.name || "its Pilot") + "'s own access."}{" "}
          A question it asks waits for you, and the routine shows Needs you. With no answer in {hold}{" "}
          {hold === 1 ? "hour" : "hours"}, it is declined.
        </small>
      </fieldset>
      {!adding && (
        <button type="button" className="sq row danger routineRemove" onClick={() => setRemoving(true)}>
          Remove routine
        </button>
      )}
    </ActionDialog>
  );
}
