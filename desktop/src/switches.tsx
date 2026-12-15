import { label, type Data } from "./api";

// The rows a thread writes when another agent, account or model takes it over (docs/CORE-API.md, "Fail over to another
// agent" and "Context handoff"). Failover and a provider switch happen inside a turn; a handoff and a model change are
// written just before the person's message they answer.
export const SWITCHES = ["failover", "provider_switch", "context_handoff", "model_change"];
const LATE = ["context_handoff", "model_change"];
const why: Record<string, string> = {
  limit: "a usage limit",
  rate_limit: "a rate limit",
  crash: "a crash",
  preempt: "preemption",
  service: "a service error",
};
const parse = (row: Data) => {
  try {
    return JSON.parse(row.body) ?? {};
  } catch {
    return {};
  }
};
const side = (s: Data | undefined) => [label(s?.agent || ""), s?.model, s?.effort].filter(Boolean).join(" ");

/** Each switch row of `rows` as one line, by row id. A handoff reads at its newest state (`context_handoff_state` of
 * the same run), a handoff sent again is not drawn, and a provider switch that only repeats its failover's hop is said
 * once. */
export function switchLines(rows: Data[]) {
  const states = new Map<string, Data>(),
    again = new Set<string>();
  for (const row of rows) {
    if (row.kind !== "context_handoff_state" && row.kind !== "context_handoff_again") continue;
    const e = parse(row);
    if (row.kind === "context_handoff_again") again.add(e.run);
    else states.set(e.run, e);
  }
  const lines = new Map<number, { text: string; failed?: boolean }>();
  // The hop a failover just said: the provider switch written right after it, in the same turn, is not said again.
  let hop = "";
  for (const row of rows) {
    if (row.role === "user") hop = "";
    if (!SWITCHES.includes(row.kind)) continue;
    const e = parse(row);
    if (!e.to) continue;
    const said = hop;
    hop = "";
    if (row.kind === "failover") {
      hop = e.from + ">" + e.to;
      lines.set(row.id, { text: e.note || "Continued on " + label(e.to || "") });
    } else if (row.kind === "provider_switch") {
      if (said === e.from + ">" + e.to) continue;
      lines.set(row.id, { text: "Switched to " + label(e.to || "") + (why[e.reason] ? " after " + why[e.reason] : "") });
    } else if (row.kind === "model_change") {
      lines.set(row.id, { text: "Switched to " + side(e.to) });
    } else if (!again.has(e.run)) {
      const at = states.get(e.run) || e;
      lines.set(row.id, at.state === "failed"
        ? { text: "Handoff to " + side(e.to) + " failed" + (at.reason ? ": " + at.reason : ""), failed: true }
        : { text: (at.state === "delivered" ? "Handed off to " : "Handing off to ") + side(e.to) });
    }
  }
  return lines;
}

/** The switch lines of one turn: the ones inside it, or (`late`) the ones written for the person's next message, which
 * close the turn. `all` is the whole thread, where a handoff's later state rows live. */
export default function Switches({ turn, all, late = false }: { turn: Data[]; all: Data[]; late?: boolean }) {
  const lines = switchLines(all);
  return turn
    .filter((row) => lines.has(row.id) && LATE.includes(row.kind) === late)
    .map((row) => {
      const { text, failed } = lines.get(row.id)!;
      return (
        <div key={row.id} className="switchLine" role="separator" aria-label={text} data-failed={failed || undefined}>
          <span>{text}</span>
        </div>
      );
    });
}
