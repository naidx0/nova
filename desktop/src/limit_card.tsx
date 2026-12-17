import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { label, reason, rpc, useQuery, type LimitHold } from "./api";
import { Clock } from "./icons";

/** "Resets in 1h 14m": whole minutes, rounded up, so it never says 0 while there is time left. Past a week, the date,
 * as the Usage page says it. */
export function resetsIn(at: number, now: number) {
  if (at <= now) return "Limit reset";
  if (at - now > 7 * 86_400_000)
    return "Resets " + new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const mins = Math.max(1, Math.ceil((at - now) / 60_000));
  const d = Math.floor(mins / 1440),
    h = Math.floor((mins % 1440) / 60),
    m = mins % 60;
  const parts = d ? [d + "d", h && h + "h"] : h ? [h + "h", m && m + "m"] : [m + "m"];
  return "Resets in " + parts.filter(Boolean).join(" ");
}

/** How long until [`resetsIn`] says something else: to the next whole minute, the reset itself last; `undefined` once
 * it has passed. */
export function untilChange(at: number, now: number) {
  const left = at - now;
  return left > 0 ? left % 60_000 || 60_000 : undefined;
}

/** The layer that comes out of the top of the chatbox while a usage limit holds the thread: which provider, when it resets, whether the turn
 * goes on by itself then, and the person's three answers. Switching only ever names another signed-in provider. Once
 * dismissed, a resume still armed stays in sight as one small line with its countdown and Cancel. */
export function LimitCard({
  hold,
  targets,
  now: fixed,
  busy,
  dismissed,
  onAuto,
  onSwitch,
  onDismiss,
  onExpire,
}: {
  hold: LimitHold;
  targets: string[];
  now?: number;
  busy?: boolean;
  dismissed?: boolean;
  onAuto: (on: boolean) => void;
  onSwitch: (to: string) => void;
  onDismiss: () => void;
  onExpire?: () => void;
}) {
  const [tick, setTick] = useState(() => Date.now());
  const expire = useRef(onExpire);
  expire.current = onExpire;
  // Wakes when the minute it shows runs out, never in between; at the reset, once, the thread reads again.
  useEffect(() => {
    if (fixed !== undefined) return;
    const wait = untilChange(hold.resets_at_ms, tick);
    if (wait === undefined) {
      expire.current?.();
      return;
    }
    const id = window.setTimeout(() => setTick(Date.now()), wait);
    return () => window.clearTimeout(id);
  }, [fixed, tick, hold.resets_at_ms]);
  const now = fixed ?? tick;
  const name = label(hold.provider);
  const to = targets.find((t) => t !== hold.provider);
  if (dismissed)
    return hold.armed ? (
      <section className="limitHold limitChip" role="status" aria-label={name + " auto-resume"}>
        <Clock />
        <span className="limitHoldLine">
          <b>{name}</b>
          <span>{resetsIn(hold.resets_at_ms, now).replace(/^Resets/, "Resumes")}</span>
        </span>
        <div className="limitHoldActions">
          <button type="button" disabled={busy} onClick={() => onAuto(false)}>
            Cancel
          </button>
        </div>
      </section>
    ) : null;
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

type ThreadLimitProps = {
  thread: string;
  hold?: LimitHold | null;
  refresh: () => void;
  report: (message: string) => void;
};

/** [`LimitCard`] for the open thread: its switch targets, the calls each answer makes, and a dismiss that lasts until
 * the next limit. */
export function ThreadLimit({ hold, ...props }: ThreadLimitProps) {
  if (!hold) return null;
  const key = JSON.stringify([props.thread, hold.id]);
  return <ThreadLimitInstance key={key} {...props} hold={hold} />;
}

function ThreadLimitInstance({ thread, hold: detail, refresh, report }: ThreadLimitProps & { hold: LimitHold }) {
  const [dismissed, dismiss] = useState(false);
  const [busy, setBusy] = useState(false);
  const [acknowledged, setAcknowledged] = useState<{ hold: LimitHold | null; before: LimitHold }>();
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  // A read started before the toggle can still repeat the old state. Let detail take over once it catches up.
  const caughtUp = acknowledged && detail !== acknowledged.before && detail.armed === acknowledged.hold?.armed;
  if (caughtUp) setAcknowledged(undefined);
  const hold = acknowledged && !caughtUp ? acknowledged.hold : detail;
  const thread_id = Number(thread);
  const ask = !!hold && !hold.waiting && !dismissed;
  const targets = useQuery<string[]>(ask ? "thread_limit_targets" : "", { thread_id }, hold?.resets_at_ms);
  if (!hold) return null;
  const act = (sent: Promise<unknown>) => {
    setBusy(true);
    sent.then(refresh, (e) => {
      if (mounted.current) report(reason(e));
    }).finally(() => setBusy(false));
  };
  return (
    <LimitCard
      hold={hold}
      targets={hold.waiting ? (hold.switch_to ? [hold.switch_to] : []) : targets.data || []}
      busy={busy}
      dismissed={dismissed}
      onAuto={(on) => act(rpc("thread_auto_resume", { thread_id, on }).then((confirmed) => {
        if (!confirmed || confirmed.id === detail.id) setAcknowledged({ hold: confirmed, before: detail });
      }))}
      onSwitch={(to) => act(rpc("thread_limit_switch", { thread_id, to }))}
      onDismiss={() => dismiss(true)}
      onExpire={refresh}
    />
  );
}

type Visit = { current: { visit: number } };

export async function finishSwap(work: Promise<unknown>, place: Visit, clear: () => void, report: (message: string) => void) {
  const visit = place.current.visit;
  try {
    await work;
    if (visit === place.current.visit) clear();
  } catch (e) {
    if (visit === place.current.visit) report(reason(e));
  }
}

/** An interrupted run's Continue, offered while the composer still points at what the run ran on. Another pick is the
 * person's answer already: their next send hands the thread over with its context, so it asks nothing here. */
export function RunAction({ thread, checkpoint, limited, provider, model, name, effort, place, clear, refresh, report }: {
  limited?: boolean;
  place: Visit;
  clear: () => void;
  thread: string;
  checkpoint: { prompt: number; agent: string; model: string; effort?: string };
  provider: string;
  model: string;
  name: string;
  effort: string;
  refresh: () => void;
  report: (message: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const picked = checkpoint.agent !== provider || (!!checkpoint.model && checkpoint.model !== model)
    || (!!checkpoint.effort && checkpoint.effort !== effort);
  if (limited || picked) return null;
  async function resume() {
    setBusy(true);
    try {
      await finishSwap(
        rpc("thread_hotswap", { thread_id: +thread, prompt: checkpoint.prompt, provider, model, effort }),
        place, clear, report,
      );
    } finally {
      refresh();
      setBusy(false);
    }
  }
  return (
    <section className="limitHold">
      <span className="limitHoldText">Run interrupted</span>
      <div className="limitHoldActions">
        <button type="button" className="primary" disabled={busy} onClick={resume}>
          {busy ? "Continuing…" : "Continue on " + name}
        </button>
      </div>
    </section>
  );
}

/** Keep the composer notices together so a limit owns recovery while it is active. */
export function ThreadActions({ thread, hold, refresh, report, unavailable, run }:
  Parameters<typeof ThreadLimit>[0] & {
    unavailable?: string;
    run?: Omit<Parameters<typeof RunAction>[0], "thread" | "refresh" | "report" | "limited">;
  }) {
  return (
    <>
      {unavailable && (
        <section className="limitHold" role="status">
          <span className="limitHoldText">{unavailable}</span>
        </section>
      )}
      {run && !unavailable && <RunAction {...run} thread={thread} limited={!!hold} refresh={refresh} report={report} />}
      {hold && <ThreadLimit thread={thread} hold={hold} refresh={refresh} report={report} />}
    </>
  );
}
