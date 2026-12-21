import { useState, type ReactNode } from "react";
import { queries, reason, rpc, useQuery, type Data, type Delegation, type SessionRow, type Subagent, type Thread } from "./api";
import { AlertCircle, ArrowLeft, BotIcon, MachineBadge, Ring } from "./icons";
import { duration, elapsed, useNow } from "./message";
import "./swarm.css";

function stateOf(child: Subagent, asked: boolean, session?: SessionRow) {
  if (asked) return "Needs you";
  if (child.stopped) return "Stopped";
  if (child.failed) return "Failed";
  if (child.done) return "Done";
  if (!child.running || session?.status === "queued" || session?.status === "waiting") return "Waiting";
  return "Running";
}

export default function Swarm({ lead, agents, detail, pending, selected, select, running, stopLead, children }: {
  lead: Pick<Thread, "id" | "title" | "agent" | "elapsed_secs">;
  agents: Subagent[];
  detail: Partial<Delegation>;
  pending: Data[];
  selected: string;
  select: (id?: string) => void;
  running: boolean;
  stopLead: () => void;
  children: ReactNode;
}) {
  const [all, expand] = useState(false);
  const [confirm, ask] = useState(false);
  const [error, report] = useState("");
  const sessions = useQuery<SessionRow[]>("thread_sessions", { thread_id: Number(lead.id) });
  const byId = new Map(sessions.data?.map(row => [String(row.id), row]));
  const approvals = new Map(pending.map(q => [String(q.item.thread_id), q.item.label]));
  const rows = agents.map(child => {
    const session = byId.get(child.id);
    const state = stateOf(child, approvals.has(child.id), session);
    return { child, session, state };
  });
  const active = agents.filter(a => a.running);
  const now = useNow(running || !!active.length);
  const count = (state: string) => rows.filter(r => r.state === state).length;
  const needs = count("Needs you");
  const waiting = count("Waiting");
  const finished = count("Done") + count("Failed") + count("Stopped");
  // Reserve space for every unsettled or selected worker before filling the remaining slots in creation order.
  const settled = rows.filter(({ child, state }) => child.done && state !== "Needs you" && child.id !== selected);
  const hidden = Math.min(settled.length, Math.max(0, rows.length - 4));
  const folded = new Set(settled.slice(settled.length - hidden));
  const traces = detail.relays?.filter(r => selected && (r.from_id === selected || r.to_id === selected || r.id === "handoff-" + selected));
  const stop = async () => {
    ask(false);
    report("");
    if (running) stopLead();
    await Promise.all(active.map(child => rpc("stopChild", { thread: lead.id, id: child.id }).catch(e => report(reason(e)))));
    queries.refresh(["home", "detail", "thread_sessions"], lead.id);
  };
  let rings = 0;
  const step = detail.step;
  return <section className="swarm" aria-label="Swarm">
    <div className="swarmHead">
      <button onClick={() => select()}><ArrowLeft />Back to thread</button>
      <b className="grow truncate">{lead.title}</b>
      {(running || !!active.length) && (confirm ? <>
        <button onClick={() => ask(false)}>Cancel</button>
        <button className="red" onClick={stop}>Confirm stop</button>
      </> : <button onClick={() => ask(true)}>Stop swarm</button>)}
    </div>
    <div className="swarmSummary num">
      <span>{count("Running")} running</span>
      <span className={needs ? "NeedsYou" : ""}>{needs} needs you</span>
      {!!waiting && <span>{waiting} waiting</span>}
      <span>{finished} finished</span>
    </div>
    {(error || sessions.error) && <p role="alert">{error || sessions.error}</p>}
    <div className="swarmBody">
      <div className="swarmTree scroll">
        <div className="swarmRow">
          <BotIcon />
          <div className="grow min-w-0">
            <b className="block truncate">Lead{lead.agent && " / " + lead.agent}</b>
            <span className="block truncate">{step ? [step.label, step.target].filter(Boolean).join(" ") : running ? "Working" : "Idle"}</span>
          </div>
          {(detail.turn_started_at_ms || !!lead.elapsed_secs) &&
            <span className="num">{detail.turn_started_at_ms ? elapsed(detail.turn_started_at_ms, now) : duration(lead.elapsed_secs)}</span>}
        </div>
        {rows.map(row => {
          if (!all && folded.has(row)) return null;
          const { child, session, state } = row;
          const activity = session?.latest || approvals.get(child.id) || child.model;
          return <button key={child.id} className="swarmRow" aria-pressed={selected === child.id} onClick={() => select(child.id)}>
            <BotIcon />
            <div className="grow min-w-0">
              <b className="block truncate">{child.title || session?.agent || child.model}</b>
              <span className={state === "Running" ? "shimmer truncate max-w-full" : "block truncate"} title={activity}>{activity}</span>
              <MachineBadge name={child.machine_name || session?.machine_name} />
            </div>
            <span className="swarmState">
              <span className={state === "Needs you" ? "NeedsYou" : state}>
                {state === "Needs you" && <AlertCircle />}
                {state === "Running" && rings++ < 2 && <Ring />}
                {state}
              </span>
              {(child.running || !!child.elapsed_secs) &&
                <span className="num">{child.started_at_ms ? elapsed(child.started_at_ms, now) : duration(child.elapsed_secs)}</span>}
            </span>
          </button>;
        })}
        {!!hidden && <button className="swarmMore" onClick={() => expand(!all)}>{all ? "Show less" : hidden + " more"}</button>}
      </div>
      {children && <section className="swarmInspector" aria-label="Worker inspector">
        <button className="swarmBack" onClick={() => select("")}><ArrowLeft />Back to swarm</button>
        {children}
        {!!traces?.length && <details className="swarmRelays" open>
          <summary>Relays</summary>
          {traces.map(r => <div key={r.id}>
            <span>{r.from_name || r.from_id} → {r.to_name || r.to_id} / {r.status}</span>
            <p>{r.message}</p>
            {r.reply && <p>{r.reply.join(" / ")}</p>}
          </div>)}
        </details>}
      </section>}
    </div>
  </section>;
}
