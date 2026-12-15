import { useEffect, useState } from "react";
import { label, reason, rpc, useQuery } from "./api";
import { Clock } from "./icons";

/** A turn a plan limit stopped: the engine's `detail.limit` (docs/CORE-API.md, "The limit card"). */
export type LimitHold = {
  provider: string;
  resets_at_ms: number;
  armed: boolean;
  waiting: boolean;
  switch_to?: string;
};

/** "Resets in 1h 14m": whole minutes, rounded up, so it never says 0 while there is time left. Past a week, the date,
 * as the Usage page says it. */
export function resetsIn(at: number, now: number) {
  if (at - now > 7 * 86_400_000)
    return "Resets " + new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const mins = Math.max(1, Math.ceil((at - now) / 60_000));
  const d = Math.floor(mins / 1440),
    h = Math.floor((mins % 1440) / 60),
    m = mins % 60;
  const parts = d ? [d + "d", h && h + "h"] : h ? [h + "h", m && m + "m"] : [m + "m"];
  return "Resets in " + parts.filter(Boolean).join(" ");
}

/** The layer that comes out of the top of the chatbox while a usage limit holds the thread: which provider, when it resets, whether the turn
 * goes on by itself then, and the person's three answers. Switching only ever names another signed-in provider. */
export function LimitCard({
  hold,
  targets,
  now: fixed,
  busy,
  onAuto,
  onSwitch,
  onDismiss,
}: {
  hold: LimitHold;
  targets: string[];
  now?: number;
  busy?: boolean;
  onAuto: (on: boolean) => void;
  onSwitch: (to: string) => void;
  onDismiss: () => void;
}) {
  const [tick, setTick] = useState(() => Date.now());
  // Wakes when the minute it shows runs out, never in between.
  useEffect(() => {
    if (fixed !== undefined) return;
    const left = hold.resets_at_ms - tick;
    if (left <= 0) return;
    const id = window.setTimeout(() => setTick(Date.now()), left % 60_000 || 60_000);
    return () => window.clearTimeout(id);
  }, [fixed, tick, hold.resets_at_ms]);
  const now = fixed ?? tick;
  const name = label(hold.provider);
  const to = targets.find((t) => t !== hold.provider);
  return (
    <section className="limitHold" role="status" aria-label={name + " usage limit"}>
      <Clock />
      <span className="limitHoldText">
        <b className="truncate">{name} reached its usage limit</b>
        <span className="limitHoldLine">
          <span>{resetsIn(hold.resets_at_ms, now)}</span>
          <span className="limitHoldState" data-armed={hold.armed}>
            {hold.armed ? "Auto-resume armed" : "Paused at limit"}
          </span>
        </span>
      </span>
      <div className="limitHoldActions">
        <button
          type="button"
          className="limitHoldAuto"
          aria-pressed={hold.armed}
          disabled={busy}
          onClick={() => onAuto(!hold.armed)}
        >
          <i aria-hidden />
          Auto-resume on reset
        </button>
        {to && (
          <button type="button" className="primary" disabled={busy} onClick={() => onSwitch(to)}>
            Switch to {label(to)} now
          </button>
        )}
        <button type="button" onClick={onDismiss}>
          Dismiss
        </button>
      </div>
    </section>
  );
}

/** [`LimitCard`] for the open thread: its switch targets, the calls each answer makes, and a dismiss that lasts until
 * the next limit. */
export function ThreadLimit({
  thread,
  hold,
  refresh,
  report,
}: {
  thread: string;
  hold?: LimitHold;
  refresh: () => void;
  report: (message: string) => void;
}) {
  const [gone, dismiss] = useState("");
  const [busy, setBusy] = useState(false);
  const key = hold ? thread + ":" + hold.resets_at_ms : "";
  const thread_id = Number(thread);
  const ask = !!hold && !hold.waiting && gone !== key;
  const targets = useQuery<string[]>(ask ? "thread_limit_targets" : "", { thread_id }, hold?.resets_at_ms);
  if (!hold || gone === key) return null;
  const act = (sent: Promise<unknown>) => {
    setBusy(true);
    sent.then(refresh, (e) => report(reason(e))).finally(() => setBusy(false));
  };
  return (
    <LimitCard
      hold={hold}
      targets={hold.waiting ? (hold.switch_to ? [hold.switch_to] : []) : targets.data || []}
      busy={busy}
      onAuto={(on) => act(rpc("thread_auto_resume", { thread_id, on }))}
      onSwitch={(to) => act(rpc("thread_limit_switch", { thread_id, to }))}
      onDismiss={() => dismiss(key)}
    />
  );
}
