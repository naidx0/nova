// Control's timeline: what runs where and when. A lane per computer; inside it a project's coding threads sit
// together, a thread on its own row with its turns as thin bars. It draws only what the store says happened
// (`runs`, docs/CORE-API.md "Command Center stations"), what runs now (the workbench rows) and what routines have
// scheduled; it folds as work grows so a busy day still reads at a glance.
import { useEffect, useState } from "react";
import { label, type Data, type Run, type Thread } from "./api";
import { ChevronDown, ChevronRight, machineIcon, ProjectMark } from "./icons";
import { Bot } from "./roster";

const MIN = 60_000;
const HOUR = 60 * MIN;
/** The zoom steps, in hours. Four fifths of the window lie behind now, one fifth ahead. */
export const ZOOMS = [1, 6, 24];
/** A lane shows at most this many rows before folding the rest into one "N more" row. */
export const LANE_ROWS = 4;
/** A project with more threads than this in a lane folds to one row. */
export const BLOCK_ROWS = 3;
/** At most this many running bars drift at once, so a busy day stays light on the GPU. */
const DRIFTING = 3;

export type SpanState = "running" | "done" | "failed" | "scheduled" | "asking";
/** A stretch of a row: a turn, a routine's run or a routine's next start. `asks` are the moments it asked the person. */
export type Span = { from: number; to: number; state: SpanState; asks: { at: number; open: boolean }[] };
export type Project = { key: string; name: string; mark: { pattern: string; tone: string } };
export type ItemState = "Needs you" | "Running" | "Failed" | "Done" | "Stopped" | "Idle" | "Scheduled";
/** A row's subject: a coding thread, or a routine with no coding thread of its own. */
export type Item = {
  id: string;
  title: string;
  project: Project;
  machine?: string;
  machineName?: string;
  state: ItemState;
  spans: Span[];
  /** The Pilot that ran it, only for a routine's work. */
  pilot?: string;
  agent?: string;
  last: number;
  thread?: string;
};
export type Row =
  | { kind: "item"; item: Item; head?: Project }
  | { kind: "block"; project: Project; items: Item[]; spans: Span[]; open: boolean }
  | { kind: "more"; count: number; open: boolean };
export type Lane = {
  key: string;
  name: string;
  form?: string;
  online: boolean;
  items: Item[];
  rows: Row[];
  running: number;
  needs: number;
  /** When its last thread last moved, for an idle computer's line. */
  last: number;
};

export const windowOf = (now: number, hours: number) => ({ start: now - hours * HOUR * 0.8, end: now + hours * HOUR * 0.2 });
const plainProject = (t: Data): Project => ({
  key: t.repo || t.workspace || "",
  name: t.workspace || "No project",
  mark: { pattern: "ring", tone: "--mark-slate" },
});
const live = (t: Data) => t.status === "Working" || t.status === "Waiting" || t.status === "NeedsYou";

/** Every coding thread and routine as a row's subject, with the turns the store recorded for it. */
export function itemsOf({ threads, runs, routines = [], pending, now, projectOf = plainProject }: {
  threads: Data[];
  runs?: Run[];
  routines?: Data[];
  pending: Set<string>;
  now: number;
  projectOf?: (t: Data) => Project;
}): Item[] {
  const turns = new Map<string, Run[]>();
  for (const r of runs || []) turns.set(r.thread_id, [...(turns.get(r.thread_id) || []), r]);
  const byThread = new Map<string, Item>();
  const out: Item[] = [];
  for (const t of threads) {
    const needs = pending.has(t.id) || t.status === "NeedsYou";
    const running = live(t);
    const spans: Span[] = [];
    for (const r of turns.get(t.id) || []) {
      const open = r.ended_at_ms == null;
      // A turn the store still holds open on a thread at rest ended when the thread last moved.
      const to = open ? (running ? now : Math.max(r.started_at_ms, t.last_at_ms || r.started_at_ms)) : r.ended_at_ms!;
      const state: SpanState = r.result === "failed" || (open && !running && t.status === "Failed") ? "failed"
        : open && running ? "running" : "done";
      spans.push({ from: r.started_at_ms, to, state, asks: (r.asks || []).map((at) => ({ at, open: false })) });
    }
    // The run going on now, even before the station has read it.
    if (running && !spans.some((s) => s.state === "running"))
      spans.push({ from: t.started_at_ms || t.last_at_ms || now, to: now, state: "running", asks: [] });
    if (needs) {
      // The run waits on the person from its last ask (else from when it last moved): nothing moves after it.
      const run = spans.find((s) => s.state === "running") || spans.at(-1);
      if (run) {
        const ask = run.asks.at(-1)?.at ?? Math.max(run.from, Math.min(now, t.last_at_ms || now));
        if (!run.asks.length) run.asks.push({ at: ask, open: true });
        else run.asks[run.asks.length - 1].open = true;
        run.state = "asking";
        run.to = now;
      }
    }
    const state: ItemState = needs ? "Needs you" : running ? "Running" : t.status === "Failed" ? "Failed"
      : t.status === "Stopped" ? "Stopped" : t.status === "Idle" ? "Idle" : "Done";
    const item: Item = {
      id: t.id, thread: t.id, title: t.title, project: projectOf(t), machine: t.machine_key || undefined,
      machineName: t.machine_name, state, spans, agent: t.agent, last: t.last_at_ms || 0,
    };
    byThread.set(t.id, item);
    out.push(item);
  }
  // A routine's work: on its coding thread's row when it has one, else on a row of its own with its Pilot's mark.
  for (const r of routines) {
    if (r.routine?.enabled === false && !r.runs?.length) continue;
    const runs: Data[] = r.runs || [];
    const home = runs.map((x) => x.thread_id != null && byThread.get(String(x.thread_id))).find(Boolean) || undefined;
    if (r.pilot_local === false && !home) continue;
    const item: Item = home || {
      id: "routine:" + r.id, title: r.title, project: { key: "", name: "Routines", mark: { pattern: "ring", tone: "--mark-slate" } },
      state: "Scheduled", spans: [], last: 0,
    };
    item.pilot = r.pilot;
    for (const x of runs) {
      if (home && x.thread_id != null && byThread.get(String(x.thread_id)) === home) continue;
      if (!["running", "done", "failed"].includes(x.status) || !x.started_at) continue;
      const running = x.status === "running";
      item.spans.push({ from: x.started_at, to: running ? now : x.ended_at || x.started_at, asks: [],
        state: running ? "running" : x.status === "failed" ? "failed" : "done" });
      item.last = Math.max(item.last, x.ended_at || x.started_at);
      if (!home && running) item.state = "Running";
      else if (!home && item.state === "Scheduled" && x.ended_at) item.state = x.status === "failed" ? "Failed" : "Done";
    }
    if (r.routine?.enabled !== false && r.next_at && r.next_at > now) {
      item.spans.push({ from: r.next_at, to: r.next_at, state: "scheduled", asks: [] });
      if (!home && item.state !== "Running") item.state = "Scheduled";
    }
    if (!home && item.spans.length) out.push(item);
  }
  return out;
}

const rank = (i: Item) => (i.state === "Needs you" ? 0 : i.state === "Running" ? 1 : 2);
const latest = (i: Item) => Math.max(i.last, ...i.spans.map((s) => s.to));
// What a folded block draws: every stretch of its threads, the live ones on top.
const merged = (items: Item[]) => items.flatMap((i) => i.spans).sort((a, b) => Number(b.state === "done") - Number(a.state === "done"));

/** The lanes: this computer first, then the others in their order; inside each, its projects' blocks in the
 * sidebar's project order (`order`), folded to fit. `open` names the lanes ("lane") and blocks ("lane/project") the
 * person unfolded. Finished work before `start` drops off. */
export function lanesOf({ items, machines, order, start, end, open }: {
  items: Item[];
  machines: Data[];
  order: string[];
  start: number;
  end: number;
  open: Set<string>;
}): Lane[] {
  const here = machines.find((m) => m.this);
  const known = machines.length ? machines : [{ key: "this", name: "This computer", this: true, online: true }];
  const lanes = new Map<string, Lane>();
  for (const m of [...known].sort((a, b) => Number(!!b.this) - Number(!!a.this)))
    lanes.set(m.this ? "this" : m.key, { key: m.this ? "this" : m.key, name: m.name || "This computer", form: m.form,
      online: !!m.online, items: [], rows: [], running: 0, needs: 0, last: 0 });
  for (const item of items) {
    const key = !item.machine || item.machine === here?.key ? "this" : item.machine;
    if (!lanes.has(key)) lanes.set(key, { key, name: item.machineName || "Another computer", online: false, items: [],
      rows: [], running: 0, needs: 0, last: 0 });
    const lane = lanes.get(key)!;
    lane.last = Math.max(lane.last, item.last);
    if (item.state === "Needs you") lane.needs++;
    if (item.state === "Running") lane.running++;
    const shown = item.spans.filter((s) => s.to >= start && s.from <= end);
    if (shown.length || item.state === "Needs you" || item.state === "Running") lane.items.push({ ...item, spans: shown });
  }
  const place = (p: Project) => {
    const at = order.indexOf(p.key);
    return at < 0 ? order.length : at;
  };
  for (const lane of lanes.values()) {
    const blocks = new Map<string, Item[]>();
    for (const item of [...lane.items].sort((a, b) => place(a.project) - place(b.project) || rank(a) - rank(b) || latest(b) - latest(a)))
      blocks.set(item.project.key, [...(blocks.get(item.project.key) || []), item]);
    const rows: Row[] = [];
    for (const [key, group] of blocks) {
      const project = group[0].project;
      const unfolded = open.has(lane.key + "/" + key);
      if (group.length > BLOCK_ROWS) rows.push({ kind: "block", project, items: group, spans: merged(group), open: unfolded });
      if (group.length <= BLOCK_ROWS || unfolded)
        group.forEach((item, i) => rows.push({ kind: "item", item, head: i === 0 && group.length <= BLOCK_ROWS ? project : undefined }));
    }
    const room = open.has(lane.key) ? rows.length : LANE_ROWS;
    const hidden = rows.slice(room);
    lane.rows = rows.slice(0, room);
    const count = hidden.reduce((n, r) => n + (r.kind === "item" ? 1 : r.kind === "block" && !r.open ? r.items.length : 0), 0);
    if (count) lane.rows.push({ kind: "more", count, open: false });
    else if (open.has(lane.key) && rows.length > LANE_ROWS) lane.rows.push({ kind: "more", count: 0, open: true });
  }
  return [...lanes.values()];
}

/** The tick marks of a window: every 10 minutes at 1 h, every hour at 6 h, every 3 hours at 24 h. */
export function ticksOf(start: number, end: number, hours: number) {
  const step = hours <= 1 ? 10 * MIN : hours <= 6 ? HOUR : 3 * HOUR;
  const zone = new Date(start).getTimezoneOffset() * MIN;
  const out: number[] = [];
  for (let t = Math.ceil((start - zone) / step) * step + zone; t <= end; t += step) out.push(t);
  return out;
}

export const clock = (t: number) => new Date(t).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
export function lasted(ms: number) {
  const m = Math.max(1, Math.round(ms / MIN));
  return m < 60 ? m + " min" : Math.floor(m / 60) + " h" + (m % 60 ? " " + (m % 60) + " min" : "");
}

/** Now, to the minute: the timeline moves on with the clock. */
export function useMinute() {
  const [now, set] = useState(() => Date.now());
  useEffect(() => {
    let id = setTimeout(function tick() {
      set(Date.now());
      id = setTimeout(tick, MIN - (Date.now() % MIN));
    }, MIN - (Date.now() % MIN));
    return () => clearTimeout(id);
  }, []);
  return now;
}

const STATE_WORDS: Record<SpanState, string> = {
  running: "Running", done: "Finished", failed: "Failed", scheduled: "Scheduled", asking: "Waiting for you",
};
function Panel({ item, lane }: { item: Item; lane: string }) {
  const span = item.spans.at(-1);
  return (
    <span className="tlPanel" role="tooltip">
      <b>{item.title}</b>
      <small>{item.project.name} on {lane}</small>
      {span && (
        <span className="tlPanelState" data-s={span.state}>
          {STATE_WORDS[span.state]}
          <span>
            {span.state === "scheduled" ? "at " + clock(span.from)
              : clock(span.from) + " to " + (span.state === "running" || span.state === "asking" ? "now" : clock(span.to)) +
                ", " + lasted(span.to - span.from)}
          </span>
        </span>
      )}
      {item.agent && <small>{label(item.agent)}</small>}
    </span>
  );
}

function Bars({ spans, start, end, drift }: { spans: Span[]; start: number; end: number; drift: () => boolean }) {
  const x = (t: number) => (Math.min(end, Math.max(start, t)) - start) / (end - start);
  return (
    <>
      {spans.map((s, i) => {
        const ask = s.asks.find((a) => a.open);
        const busy = s.state === "asking" && ask ? ask.at : s.to;
        return (
          <span key={i}>
            <span className="tlBar" data-s={s.state === "asking" ? "done" : s.state}
              data-drift={(s.state === "running" && drift()) || undefined}
              style={{ "--x": x(s.from), "--w": x(busy) - x(s.from) } as React.CSSProperties}>
              {s.state === "running" && <i />}
            </span>
            {ask && <span className="tlWash" style={{ "--x": x(ask.at), "--w": x(s.to) - x(ask.at) } as React.CSSProperties} />}
            {s.asks.map((a) => a.at >= start && a.at <= end && (
              <span key={a.at} className="tlTick" data-open={a.open || undefined} style={{ "--x": x(a.at) } as React.CSSProperties} />
            ))}
          </span>
        );
      })}
    </>
  );
}

/** The timeline card: the zoom, the hours, a lane per computer and the still line at now. */
export function Timeline({ lanes, now, hours, zoom, toggle, open }: {
  lanes: Lane[];
  now: number;
  hours: number;
  zoom: (hours: number) => void;
  toggle: (key: string) => void;
  open: (item: Item) => void;
}) {
  const { start, end } = windowOf(now, hours);
  const x = (t: number) => (t - start) / (end - start);
  let drifting = 0;
  const drift = () => drifting++ < DRIFTING;
  return (
    <section className="tl" aria-label="What runs where">
      <div className="tlHead">
        <div className="segs tlZoom" role="group" aria-label="Zoom">
          {ZOOMS.map((h) => (
            <button key={h} type="button" aria-pressed={h === hours} onClick={() => zoom(h)}>{h + " h"}</button>
          ))}
        </div>
        <div className="tlAxis" aria-hidden>
          {ticksOf(start, end, hours).filter((t) => Math.abs(x(t) - x(now)) > 0.06).map((t) => (
            <span key={t} style={{ "--x": x(t) } as React.CSSProperties}>{clock(t)}</span>
          ))}
          <span className="tlNowLabel" style={{ "--x": x(now) } as React.CSSProperties}>{clock(now)}</span>
        </div>
      </div>
      <div className="tlBody" style={{ "--now": x(now) } as React.CSSProperties}>
        {lanes.map((lane) => {
          const Icon = machineIcon(lane.form);
          const idle = !lane.rows.length;
          const sub = !lane.online && lane.key !== "this" ? "Offline"
            : idle ? (lane.last ? "Idle since " + clock(lane.last) : "Nothing ran here")
              : [lane.running && lane.running + " running", lane.needs && lane.needs + " needs you"].filter(Boolean).join(", ") || "Idle";
          return (
            <div className="tlLane" key={lane.key} data-idle={idle || undefined}>
              <div className="tlMachine">
                <Icon />
                <b>{lane.name}</b>
                <small>
                  {lane.needs && !idle ? <>{lane.running ? lane.running + " running, " : ""}<span className="needs">{lane.needs} needs you</span></> : sub}
                </small>
              </div>
              <div className="tlRows">
                {lane.rows.map((row) => {
                  if (row.kind === "more")
                    return (
                      <div className="tlRow tlMore" key="more">
                        <span />
                        <button type="button" aria-expanded={row.open} onClick={() => toggle(lane.key)}>
                          {row.open ? "Show less" : row.count + " more"}
                          {row.open ? <ChevronDown /> : <ChevronRight />}
                        </button>
                      </div>
                    );
                  if (row.kind === "block")
                    return (
                      <div className="tlRow tlBlock" key={"block:" + row.project.key}>
                        <span className="tlProject"><ProjectMark {...row.project.mark} /><span>{row.project.name}</span></span>
                        <div className="tlTrack">
                          <button type="button" className="tlLabel" aria-expanded={row.open} style={{ "--x": 0 } as React.CSSProperties}
                            onClick={() => toggle(lane.key + "/" + row.project.key)}>
                            <span>{row.items.length} threads</span>
                            {row.open ? <ChevronDown /> : <ChevronRight />}
                          </button>
                          {!row.open && <Bars spans={row.spans} start={start} end={end} drift={drift} />}
                        </div>
                      </div>
                    );
                  const { item, head } = row;
                  const first = Math.min(...item.spans.map((s) => s.from), now);
                  return (
                    <div className="tlRow" key={item.id} data-head={head ? "" : undefined}>
                      <span className="tlProject">{head && <><ProjectMark {...head.mark} /><span>{head.name}</span></>}</span>
                      <div className="tlTrack">
                        <button type="button" className="tlLabel" data-state={item.state}
                          style={{ "--x": Math.min(0.55, Math.max(0, x(first))) } as React.CSSProperties} onClick={() => open(item)}>
                          <ProjectMark {...item.project.mark} />
                          <span>{item.title}</span>
                          {item.pilot && <Bot id={item.pilot} size={12} state="idle" />}
                          <Panel item={item} lane={lane.name} />
                        </button>
                        <Bars spans={item.spans} start={start} end={end} drift={drift} />
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          );
        })}
        <span className="tlNow" aria-hidden />
      </div>
    </section>
  );
}
