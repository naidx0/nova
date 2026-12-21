import { Activity, ChevronRight } from "./icons";
import { lazy, memo, Suspense, useLayoutEffect, useMemo, useRef, useState } from "react";
import { shortCount } from "./message";
import type { Data, Provider } from "./api";
import { place } from "./menu";

// A figure that rolls its digits when it changes (Number Flow), in tabular
// figures. Number Flow loads after the launch chunk; until it is in, and on a
// server render, the same figure is plain text. Its label is the figure as text.
const Flow = lazy(() => import("@number-flow/react"));
export type Format = Intl.NumberFormatOptions & { notation?: "standard" | "compact" };
// Tokens with K, M and B, three significant digits: 1.23M, 12.3M, 123M.
export const asTokens: Format = { notation: "compact", maximumSignificantDigits: 3 };
// Dollars with exactly two decimals and no compaction.
export const asUsd: Format = { style: "currency", currency: "USD" };
export function Figure({ value, format, suffix = "" }: { value: number; format?: Format; suffix?: string }) {
  const text = new Intl.NumberFormat("en-US", format).format(value) + suffix;
  return (
    <Suspense fallback={<span className="fig">{text}</span>}>
      <Flow className="fig" value={value} format={format} suffix={suffix || undefined} locales="en-US" aria-label={text} />
    </Suspense>
  );
}

type Props = { limits: Data[]; open: () => void };

function Gauge({ label, percent, suffix = "%", alternate, breakdown, description, provider, open, expanded, mark, tick }: {
  tick?: number;
  mark?: number;
  breakdown?: React.ReactNode;
  label?: string; percent?: number; suffix?: string; alternate?: string; description: string;
  provider?: string; open: () => void; expanded: boolean;
}) {
  return (
    <button className={label === "Context" ? "footMeters context" : "footMeters"}
      data-trigger data-provider={provider} onClick={open} aria-expanded={expanded}
      aria-label={description + (alternate ? ". " + alternate : "")}
      style={percent === undefined ? undefined : { "--fill": Math.min(100, Math.max(0, percent)) + "%" } as React.CSSProperties}>
      {percent !== undefined && <i className="gaugeFill" aria-hidden />}
      {mark !== undefined && <b className="mark" style={{ left: Math.min(100, mark * 100) + "%" }} />}
      {tick !== undefined && <i className="gaugePace" style={{ left: tick + "%" }} />}
      <span className="gaugeReading">
        {label && <span>{label}</span>}
        {percent === undefined ? "—" : percent + suffix}
      </span>
      {alternate && <span className="gaugeAlt">{alternate}</span>}
      {breakdown && <span className="contextTip num" aria-hidden>{breakdown}</span>}
    </button>
  );
}

// A span of time as a reset timer says it: 3d 4h, 1h 50m, 12m.
export function span(ms: number) {
  const s = Math.max(0, Math.round(ms / 1000));
  if (s >= 86400) return Math.floor(s / 86400) + "d " + Math.floor((s % 86400) / 3600) + "h";
  if (s >= 3600) return Math.floor(s / 3600) + "h " + Math.floor((s % 3600) / 60) + "m";
  return Math.max(1, Math.floor(s / 60)) + "m";
}

// When a window resets: "Resets in 2h 30m", or past a week "Resets Jan 8"; `short` is the time alone, for a narrow list.
function resetLabel(at: number, now: number, short = false) {
  if (!(at > now)) return "";
  const far = at - now > 7 * 86400000;
  const when = far ? new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" }) : span(at - now);
  return short ? when : (far ? "Resets " : "Resets in ") + when;
}

// Where a plan window stands against even pace: the tick is how much of the
// window has passed, so usage past it runs out before the reset. A window with
// no length or reset time has no pace, never a guessed one.
export type Pace = {
  k: "out" | "ahead" | "under" | "on" | "unknown";
  tick?: number;
  line: string;
};
export function pace(w: Data, now = Date.now()): Pace {
  const used = Math.max(0, Number(w.used_pct) || 0);
  const left = w.resets_at ? w.resets_at - now : undefined;
  const length = w.window_mins * 60000;
  const tick = length > 0 && left !== undefined && left > 0 && left <= length ? 100 * (1 - left / length) : undefined;
  if (used >= 100) return { k: "out", tick, line: "Used up" };
  if (tick === undefined) return { k: "unknown", line: resetLabel(w.resets_at, now) };
  if (used > tick + 5) return { k: "ahead", tick, line: "Above pace" };
  if (used < tick - 5) return { k: "under", tick, line: "Behind pace" };
  return { k: "on", tick, line: "On pace" };
}

// What is left of a plan window, to a tenth of a point.
export const leftOf = (w: Data) => Math.round(10 * (100 - Math.min(100, Math.max(0, Number(w.used_pct) || 0)))) / 10;

export const windowLabel = (w: Data) =>
  String(w.label || "").split(String.fromCharCode(183)).join("/");

// One plan window on one line: its name, a bar of what is left, the percent left and when it resets. The bar's tick is
// what even pace would leave; the pace verdict rides in the title, and the figure turns amber when ahead of it.
export function PlanWindow({ provider, w, now = Date.now(), compact = false, rail = false }: {
  provider: string; w: Data; now?: number; compact?: boolean; rail?: boolean;
}) {
  const p = pace(w, now);
  const left = leftOf(w);
  const even = p.tick === undefined ? undefined : 100 - p.tick;
  const name = windowLabel(w);
  const reset = resetLabel(w.resets_at, now, compact);
  const fraction = rail && left === 0 && w.used_pct < 100;
  return (
    <div className={"um is-" + p.k} title={rail ? undefined : name + ": " + left + "% left" + (p.line ? ". " + p.line : "")}>
      <span className="um-l">{name}</span>
      <QuotaBar provider={provider} name={name} left={left} even={even} text={(fraction ? "<1" : left) + "% left"} />
      <span className="um-f">{fraction ? "<1% left" : <Figure value={left} suffix="% left" />}</span>
      {reset && (
        <small className="um-reset" title={resetLabel(w.resets_at, now) + ", " + new Date(w.resets_at).toLocaleString()}>
          {reset}
        </small>
      )}
    </div>
  );
}

// A plan window's bar: filled to what is left in the provider's colour, its tick at what even pace would leave.
function QuotaBar({ provider, name, left, even, text = left + "% left" }: {
  provider: string;
  name: string;
  left: number;
  even?: number;
  text?: string;
}) {
  return (
    <span className="quotaBar" data-provider={provider.split("@")[0]} role="meter"
      aria-label={nameOf(provider) + " " + name} aria-valuemin={0} aria-valuemax={100} aria-valuenow={left}
      aria-valuetext={text} style={{ "--fill": left / 100 } as React.CSSProperties}>
      <i />
      {even !== undefined && <b className="quotaPace" style={{ left: even + "%" }} title={"Even pace leaves " + Math.round(even) + "%"} />}
    </span>
  );
}

// The tokens at which a provider's CLI compacts a session by itself, at its
// default: Claude Code keeps 33K free under its window, Codex compacts at nine
// tenths. A value the engine reports wins; other CLIs do not compact.
export function compactAt(provider?: string, max?: number, reported?: number | null) {
  if (reported === null) return;
  if (reported && reported > 0) return reported;
  if (!max || max <= 0) return;
  if (provider?.startsWith("claude")) return max > 33000 ? max - 33000 : undefined;
  if (provider?.startsWith("codex")) return Math.floor(max * 0.9);
}

export const nameOf = (id: string) => id.charAt(0).toUpperCase() + id.slice(1);
import { windowsOf, reportsLimit } from "./quota_windows";
export { windowsOf, reportsLimit } from "./quota_windows";
const weekly = (w: Data) => w.id === "weekly" || w.id === "weekly:all_models" ||
  (!String(w.id).startsWith("weekly:") && /\bweekly\b/i.test(w.label));
// Match the bridge's meters projection when the rail falls back to raw limits.
// Model-specific windows belong in the Usage breakdown.
function railAccount(a: Data): Data {
  const unknown = a.state?.state === "unknown" || a.state?.why;
  const windows = unknown ? [] : windowsOf(a).filter((w) =>
    !w.id || w.id === "five_hour" || weekly(w),
  );
  return { ...a, windows };
}
// Reserve zero for exhausted plans, even when less than one percent remains.
const railLeft = (w: Data) => w.used_pct > 99 ? Math.max(0, 100 - w.used_pct) : Math.round(leftOf(w));
const railPercent = (left: number) => left > 0 && left < 1 ? "<1" : left;
/** The least left of any plan, as the rail counts it, with whose plan it is; none while no plan reports a limit. */
export function lowestLeft(limits: Data[]) {
  let low: { left: number; text: string; provider: string } | undefined;
  for (const a of limits)
    for (const w of railAccount(a).windows) {
      const left = railLeft(w);
      if (!low || left < low.left) low = { left, text: String(railPercent(left)), provider: a.provider };
    }
  return low;
}
function describe(accounts: Data[], percent: (w: Data) => number | string = w => Math.round(leftOf(w))) {
  return (
    accounts
      .filter(reportsLimit)
      .map((a) => {
        const rows = windowsOf(a).map(
          (w) =>
            windowLabel(w) +
            " " +
            percent(w) +
            "% left",
        );
        const stamp = a.state?.observed_at;
        const account = [
          nameOf(a.provider),
          a.account_label,
          a.plan,
          stamp && "as of " + new Date(stamp).toLocaleTimeString(),
        ]
          .filter(Boolean)
          .join("  ");
        return [account, ...(rows.length ? rows : ["Reset since the last reading"])].join(
          "\n",
        );
      })
      .join("\n\n") || "Plan quota unavailable"
  );
}
// A provider's plan left, once, beside its name in the model list: its tightest window's bar and percent left, the
// rail's reading. No reading, or one the engine marks unknown, shows nothing: never a guessed 0%.
export function PlanLeft({ provider, plans, now = Date.now() }: { provider: string; plans: Data[]; now?: number }) {
  const w = plans.flatMap((a) => railAccount(a).windows).sort((a, b) => b.used_pct - a.used_pct)[0];
  if (!w) return null;
  const p = pace(w, now);
  const left = railLeft(w);
  const name = windowLabel(w) || "Plan";
  return (
    <span className={"planLeft is-" + p.k} title={name + ": " + railPercent(left) + "% left" + (p.line ? ". " + p.line : "")}>
      <QuotaBar provider={provider} name={name} left={left} even={p.tick === undefined ? undefined : 100 - p.tick} />
      <span className="planLeftFigure">{railPercent(left)}% left</span>
    </span>
  );
}
// The three tightest plans fit on the rail. The card and accessible name keep every plan.
const RailRings = memo(function RailRings({ plans }: { plans: { provider: string; left: number }[] }) {
  const rings = plans.length > 3 ? plans.slice().sort((a, b) => a.left - b.left).slice(0, 3) : plans;
  return (
    <svg className="railRings" viewBox="-18 -18 36 36" aria-hidden="true" fill="none" strokeWidth="3.5">
      {rings.map(({ provider, left }, i) => {
        const r = 16 - 5 * i;
        return (
          <g key={i} className="usageInk" data-provider={provider.split("@")[0]}>
            <circle r={r} />
            <circle pathLength="100" r={r} strokeDasharray={left + " 100"} />
          </g>
        );
      })}
    </svg>
  );
});

function railUsage(limits: Data[]) {
  const accounts = limits.map(railAccount);
  const plans = accounts.flatMap(({ provider, windows }) => {
    if (!windows.length) return [];
    const week = windows.find(weekly);
    return [{ provider, left: week ? railLeft(week) : Math.min(...windows.map(railLeft)) }];
  });
  const description = describe(accounts, w => railPercent(railLeft(w)));
  const lowest = Math.min(...plans.map(p => p.left));
  const summary = plans.length > 1 ? "Lowest: " + railPercent(lowest) + "% left across " + plans.length + " plans. " : "";
  return { accounts, plans, label: "Usage " + summary + description };
}

export const Quota = memo(function Quota({ limits, providers, open }: Props & { providers?: Provider[] }) {
  // Refresh expired windows on the next minute tick even if the readings haven't changed.
  const minute = Math.floor(Date.now() / 60000);
  const { accounts, plans, label } = useMemo(() => railUsage(limits), [limits, minute]);
  const [mode, show] = useState<"" | "peek" | "pinned">("");
  const timer = useRef(0);
  const button = useRef<HTMLButtonElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const visible = !!mode;
  function close() {
    clearTimeout(timer.current);
    show("");
  }
  useLayoutEffect(() => () => clearTimeout(timer.current), []);
  useLayoutEffect(() => {
    if (!visible) return;
    const trigger = button.current!;
    const node = card.current!;
    const position = () => void place(trigger, node, "right-end", 12);
    const outside = (e: PointerEvent) => {
      if (!trigger.parentElement!.contains(e.target as Node)) close();
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      if (node.contains(document.activeElement)) trigger.focus({ preventScroll: true });
      close();
    };
    node.showPopover();
    position();
    const observer = new ResizeObserver(position);
    observer.observe(node);
    window.addEventListener("resize", position);
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("keydown", escape, true);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", position);
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("keydown", escape, true);
    };
  }, [visible]);

  return (
    <div className="usageDock"
      onMouseEnter={() => {
        clearTimeout(timer.current);
        if (!visible) timer.current = window.setTimeout(() => show("peek"), 450);
      }}
      onMouseLeave={() => {
        clearTimeout(timer.current);
        if (mode === "peek" && !button.current?.matches(":focus-visible") && !card.current?.matches(":focus-within"))
          timer.current = window.setTimeout(close, 160);
      }}
      onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) close(); }}>
      <button ref={button} className="usageMeter" aria-haspopup="dialog" aria-expanded={visible}
        aria-label={label}
        onFocus={e => { if (!visible && e.currentTarget.matches(":focus-visible")) show("peek"); }}
        onClick={() => {
          clearTimeout(timer.current);
          show(mode === "pinned" ? "" : "pinned");
        }}>
        {plans.length ? <RailRings plans={plans} /> : "No data"}
      </button>
      {visible && (
        <div ref={card} popover="manual" className="menu usagePop" role="dialog" tabIndex={-1} aria-label="Plan usage">
          <UsageList limits={accounts} providers={providers} rail open={() => { close(); open(); }} />
        </div>
      )}
    </div>
  );
});

export function contextPercent(detail?: Data) {
  if (!(detail?.context_max > 0) || !Number.isFinite(detail?.context_used)) return;
  return Math.min(100, Math.round((100 * detail!.context_used) / detail!.context_max));
}

export function Footer({
  limits,
  provider,
  account,
  detail,
  open,
  children,
  covered,
  expanded = false,
}: Props & {
  provider?: string;
  account?: string;
  detail?: Data;
  children?: React.ReactNode;
  covered?: boolean;
  expanded?: boolean;
}) {
  const plans = limits.filter(
    (a) => a.provider === provider && (!account || a.account_id === account),
  );
  const highest = plans.flatMap(windowsOf).sort((a, b) => b.used_pct - a.used_pct)[0];
  const plan = highest && Math.round(leftOf(highest));
  const now = Date.now();
  const tick = highest && pace(highest, now).tick;
  const id = provider?.split("@")[0];
  const context = contextPercent(detail);
  const compact = compactAt(provider, detail?.context_max, detail?.context_compact);
  const mark = compact && detail?.context_max ? compact / detail.context_max : undefined;
  const tokens = context === undefined ? "" :
    detail!.context_used.toLocaleString("en-US") + " of " + detail!.context_max.toLocaleString("en-US") + " tokens";
  const threshold = compact ? "Auto-compact at " + compact.toLocaleString("en-US") : "";
  const tip =
    context === undefined
      ? "Context window unavailable"
      : "Context " + context + "% used" +
        (mark === undefined ? "" : ". Compacts at " + Math.round(mark * 100) + "%");
  return (
    <footer inert={covered}>
      {children}
      <div className="grow" />
      <Gauge provider={id} percent={plan} suffix="% left" tick={tick === undefined ? undefined : 100 - tick}
        alternate={highest?.resets_at > now ? span(highest.resets_at - now) : undefined}
        description={describe(plans)} open={open} expanded={expanded} />
      {detail && <Gauge label="Context" percent={context} description={[tip, tokens, threshold].filter(Boolean).join(". ")} mark={mark}
        breakdown={tokens && <><strong>{tokens}</strong>{threshold}</>}
        alternate={context === undefined ? undefined :
          (shortCount(detail.context_used) + " / " + shortCount(detail.context_max)).toLowerCase()}
        open={open} expanded={expanded} />}
    </footer>
  );
}

type BreakdownProps = { limits: Data[]; providers?: Provider[]; rail?: boolean };
export function PlanBreakdown({ limits, providers, rail }: BreakdownProps) {
  const now = Date.now();
  const shown = limits.filter(reportsLimit);
  if (!shown.length) return <p className="muted usageNone">No plan limits reported</p>;
  return shown.map((a) => {
    const windows = windowsOf(a);
    const provider = a.provider.split("@")[0];
    if (rail) windows.sort((a, b) => Number(weekly(b)) - Number(weekly(a)));
    return (
      <section key={a.provider + "/" + a.account_id} className="usageAccount">
        <div className="usageWho">
          <b>{providers?.find((p) => p.id === a.provider)?.name || nameOf(provider)}</b>
          <span className="truncate">{[a.account_label, a.plan].filter(Boolean).join("  ")}</span>
        </div>
        {windows.map((w) => (
          <PlanWindow key={w.id || w.label} provider={a.provider} w={w} now={now} compact rail={rail} />
        ))}
        {!windows.length && <p className="muted">Reset since the last reading</p>}
      </section>
    );
  });
}

const RailBreakdown = memo(PlanBreakdown);

export function UsageList({ limits, providers, open, rail }: BreakdownProps & { open: () => void }) {
  const Breakdown = rail ? RailBreakdown : PlanBreakdown;
  return (
    <>
      <Breakdown limits={limits} providers={providers} rail={rail} />
      <button className="wide usageOpen" onClick={open}>
        <Activity />
        Open Usage
        <ChevronRight className="ml-auto" />
      </button>
    </>
  );
}

type Day = {
  total: number;
  date: Date;
  values: number[];
  models: Record<string, number>;
};

// One day as a solid column, a segment per model from the bottom, each as tall as its tokens on the range's scale.
const DaySegments = memo(function DaySegments({ values, scale }: { values: number[]; scale: number }) {
  return values.map((n, i) =>
    n > 0 ? <i key={i} className={"paint" + i} style={{ "--share": (100 * n) / scale + "%" } as React.CSSProperties} /> : null,
  );
});

function DayTip({ day, models }: { day: Day; models: string[] }) {
  const tip = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const node = tip.current!;
    // Beside its day, flipped to the other side and shifted to stay in the
    // window (Floating UI); the clamp holds it until Floating UI is in.
    const position = () => {
      const bar = node.parentElement!.getBoundingClientRect();
      const x = bar.left + bar.width / 2;
      const left =
        x < innerWidth / 2 ? bar.right + 8 : bar.left - node.offsetWidth - 8;
      node.style.left =
        Math.max(8, Math.min(left, innerWidth - node.offsetWidth - 8)) + "px";
      node.style.top =
        Math.max(8, Math.min(bar.top, innerHeight - node.offsetHeight - 8)) +
        "px";
      void place(node.parentElement!, node, "right-start", 8);
    };
    node.showPopover();
    position();
    window.addEventListener("scroll", position, true);
    window.addEventListener("resize", position);
    return () => {
      window.removeEventListener("scroll", position, true);
      window.removeEventListener("resize", position);
    };
  }, []);
  return (
    <div
      ref={tip}
      popover="manual"
      role="tooltip"
      className="tooltip fixed! m-0! max-h-dvh text-(color:--t1)"
      style={{
        inset: "auto",
        maxWidth: "min(24rem,90vw)",
      }}
    >
      <div className="line">
        <span className="text-(color:--quiet) text-xs">
          {day.date.toLocaleDateString("en-US", {
            month: "short",
            day: "numeric",
            year: "numeric",
          })}
        </span>
        <b>{shortCount(day.total)} tokens</b>
      </div>
      {Object.entries(day.models)
        .sort((a, b) => b[1] - a[1])
        .map(([m, n]) => (
          <div className="line" key={m}>
            <span className="min-w-0">
              <i
                className={
                  "shrink-0 paint" +
                  (models.includes(m) ? models.indexOf(m) : 3)
                }
              />
              <span className="break-all">{m}</span>
            </span>
            <span className="text-xs">{shortCount(n)}</span>
          </div>
        ))}
    </div>
  );
}

// Daily tokens as solid columns on one scale for the range, one per day, each split by model. The arrow keys move
// between days, and a day's tooltip lists its models.
export function DailyBars({
  days,
  models,
  peak,
}: {
  days: Day[];
  models: string[];
  peak: number;
}) {
  const [hover, show] = useState<number>();
  const [focus, move] = useState(0);
  const range = days.length;
  const unit = Math.max(1, 10 ** Math.floor(Math.log10(Math.max(1, peak) / 4)));
  const scale = Math.ceil(Math.max(1, peak) / (4 * unit)) * 4 * unit;
  const date = (day: Day) =>
    day.date.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  return (
    <div className="dayBars">
      <div className="dayScale">
        {[4, 3, 2, 1, 0].map((t) => (
          <span key={t}>{shortCount((scale * t) / 4)}</span>
        ))}
      </div>
      <div className={"chart period" + range} onMouseLeave={() => show(undefined)}>
        {days.map((day, i) => (
          <div
            key={i}
            className="bar"
            role="img"
            tabIndex={i === focus ? 0 : -1}
            data-active={hover === i || undefined}
            aria-label={day.date.toDateString() + " " + shortCount(day.total) + " tokens"}
            onMouseEnter={() => show(i)}
            onFocus={() => {
              move(i);
              show(i);
            }}
            onBlur={() => show(undefined)}
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                show(undefined);
                return;
              }
              const step: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, Home: -i, End: range - i - 1 };
              if (!(e.key in step)) return;
              e.preventDefault();
              const bars = e.currentTarget.parentElement!.querySelectorAll<HTMLElement>(".bar");
              bars[Math.max(0, Math.min(range - 1, i + step[e.key]))].focus();
            }}
          >
            <DaySegments values={day.values} scale={scale} />
            {hover === i && <DayTip day={day} models={models} />}
          </div>
        ))}
      </div>
      <div className="dayDates muted">
        <span>{date(days[0])}</span>
        <span>{date(days[Math.floor(range / 2)])}</span>
        <span>Today</span>
      </div>
    </div>
  );
}
