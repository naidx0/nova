import { lazy, memo, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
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
export function Meter({ value, cells }: { value?: number; cells: number }) {
  return (
    <span className="meter" aria-hidden>
      {Array.from({ length: cells }, (_, i) => (
        <i key={i} className={value != null && i < Math.round(value * cells) ? "on" : ""} />
      ))}
    </span>
  );
}

function Gauge({ label, percent, alternate, description, provider, open, expanded, mark, tick }: {
  tick?: number;
  mark?: number;
  label?: string; percent?: number; alternate?: string; description: string;
  provider?: string; open: () => void; expanded: boolean;
}) {
  return (
    <button className={label === "Context" ? "footMeters context" : "footMeters"}
      data-trigger data-provider={provider} onClick={open} aria-expanded={expanded}
      aria-label={description + (alternate ? ". " + alternate : "")}
      style={percent === undefined ? undefined : { "--used": Math.min(100, Math.max(0, percent)) + "%" } as React.CSSProperties}>
      {percent !== undefined && <i className="gaugeFill" aria-hidden />}
      {mark !== undefined && <b className="mark" style={{ left: Math.min(100, mark * 100) + "%" }} />}
      {tick !== undefined && <i className="gaugePace" style={{ left: tick + "%" }} />}
      <span className="gaugeReading">
        {label && <span>{label}</span>}
        {percent === undefined ? "—" : percent + "%"}
      </span>
      {alternate && <span className="gaugeAlt">{alternate}</span>}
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

function resetLabel(at: number, now: number) {
  if (!(at > now)) return "";
  return at - now > 7 * 86400000
    ? "Resets " + new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" })
    : "Resets in " + span(at - now);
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

export const windowLabel = (w: Data) =>
  String(w.label || "").split(String.fromCharCode(183)).join("/");

export function PlanWindow({ provider, w, now = Date.now() }: { provider: string; w: Data; now?: number }) {
  const p = pace(w, now);
  const used = Math.min(100, Math.max(0, w.used_pct));
  const name = windowLabel(w);
  const reset = p.k === "unknown" ? p.line : resetLabel(w.resets_at, now);
  return (
    <div className={"um is-" + p.k} title={name + ": " + used + "% used" + (p.line ? ". " + p.line : "")}>
      <span className="um-l">{name}</span>
      <span className="um-f"><Figure value={used} suffix="%" /></span>
      <span className="quotaGrid" data-provider={provider.split("@")[0]} role="meter"
        aria-label={nameOf(provider) + " " + name} aria-valuemin={0} aria-valuemax={100} aria-valuenow={used}>
        {Array.from({ length: 20 }, (_, i) => {
          // Read across each row. A partial square and the pace tick use the same five-point scale.
          const fill = used - i * 5;
          const tick = p.tick === undefined ? -1 : p.tick - i * 5;
          return (
            <i key={i} className={fill >= 5 ? "on" : undefined}>
              {fill > 0 && fill < 5 && <span style={{ width: fill * 20 + "%" }} />}
              {tick >= 0 && tick < 5 && <b style={{ left: tick * 20 + "%" }} title={"Even pace " + Math.round(p.tick!) + "%"} />}
            </i>
          );
        })}
      </span>
      {reset && <small className="um-reset" title={new Date(w.resets_at).toLocaleString()}>{reset}</small>}
      {p.k !== "unknown" && <small className="um-p">{p.line}</small>}
    </div>
  );
}

// The tokens at which a provider's CLI compacts a session by itself, at its
// default: Claude Code keeps 33K free under its window, Codex compacts at nine
// tenths. A value the engine reports wins; other CLIs do not compact.
export function compactAt(provider?: string, max?: number, reported?: number) {
  if (reported && reported > 0) return reported;
  if (!max || max <= 0) return;
  if (provider?.startsWith("claude")) return max > 33000 ? max - 33000 : undefined;
  if (provider?.startsWith("codex")) return Math.floor(max * 0.9);
}

const nameOf = (id: string) => id.charAt(0).toUpperCase() + id.slice(1);
const reportedWindows = (a: Data): Data[] => a.windows || [a.session, a.weekly].filter(Boolean);
// After a reset the engine can send no windows and mark the last reading as lapsed.
export const reportsLimit = (a: Data) => reportedWindows(a).length > 0 || a.state?.why === "lapsed";
export function windowsOf(a: Data): Data[] {
  return reportedWindows(a).filter(
    (w: Data) =>
      Number.isFinite(w.used_pct) && (!w.resets_at || w.resets_at > Date.now()),
  );
}
function peak(accounts: Data[]) {
  const values = accounts.flatMap(windowsOf).map((w) => w.used_pct);
  return values.length ? Math.round(Math.max(...values)) : undefined;
}
function describe(accounts: Data[]) {
  return (
    accounts
      .filter(reportsLimit)
      .map((a) => {
        const rows = windowsOf(a).map(
          (w) =>
            windowLabel(w) +
            " " +
            Math.round(w.used_pct) +
            "% used",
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
// The rail's bar for one plan: solid, its fill scaled from the left (theme.css .railBar), amber past four fifths.
function RailBar({ pct }: { pct?: number }) {
  return (
    <span className="railBar" style={{ "--v": (pct ?? 0) / 100 } as React.CSSProperties} data-high={(pct ?? 0) >= 80 || undefined}>
      <i />
    </span>
  );
}
export function Quota({ limits, open }: Props) {
  const plans = limits.filter((a) => windowsOf(a).length);
  const pct = peak(plans);
  const description = describe(limits);
  return (
    <button
      className="usageMeter h-auto! shrink-0"
      title="Usage"
      onClick={open}
      aria-label={"Usage " + description}
    >
      {plans.length > 1 ? (
        <span className="flex flex-col gap-1 py-1">
          {plans.map((a) => (
            <span key={a.provider + "/" + a.account_id} aria-label={describe([a])}>
              <RailBar pct={peak([a])} />
            </span>
          ))}
        </span>
      ) : (
        <>
          <RailBar pct={pct} />
          {pct === undefined ? "—" : <Figure value={pct} suffix="%" />}
        </>
      )}
      <span className="tooltip max-h-80 overflow-auto" role="tooltip">
        {description.split("\n").map((line, i) => <span key={i}>{line}</span>)}
      </span>
    </button>
  );
}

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
  const plan = highest && Math.round(highest.used_pct);
  const now = Date.now();
  const id = provider?.split("@")[0];
  const context = contextPercent(detail);
  const compact = compactAt(provider, detail?.context_max, detail?.context_compact);
  const mark = compact && detail?.context_max ? compact / detail.context_max : undefined;
  const tip =
    context === undefined
      ? "Context window unavailable"
      : "Context " + context + "% used" +
        (mark === undefined ? "" : ". Compacts at " + Math.round(mark * 100) + "%");
  return (
    <footer inert={covered}>
      {children}
      <div className="grow" />
      <Gauge provider={id} percent={plan} tick={highest && pace(highest, now).tick}
        alternate={highest?.resets_at > now ? span(highest.resets_at - now) : undefined}
        description={describe(plans)} open={open} expanded={expanded} />
      {detail && <Gauge label="Context" percent={context} description={tip} mark={mark}
        alternate={context === undefined ? undefined :
          (shortCount(detail.context_used) + " / " + shortCount(detail.context_max)).toLowerCase()}
        open={open} expanded={expanded} />}
    </footer>
  );
}

export function PlanBreakdown({ limits, providers }: { limits: Data[]; providers?: Provider[] }) {
  const now = Date.now();
  const shown = limits.filter(reportsLimit);
  if (!shown.length) return <p className="muted usageNone">No plan limits reported</p>;
  return shown.map((a) => (
    <section key={a.provider + "/" + a.account_id} className="usageAccount">
      <div className="usageWho">
        <b>{providers?.find((p) => p.id === a.provider)?.name || nameOf(a.provider)}</b>
        <span className="truncate">{[a.account_label, a.plan].filter(Boolean).join("  ")}</span>
      </div>
      {windowsOf(a).map((w) => (
        <PlanWindow key={w.id || w.label} provider={a.provider} w={w} now={now} />
      ))}
      {!windowsOf(a).length && <p className="muted">Reset since the last reading</p>}
    </section>
  ));
}

type Day = {
  total: number;
  date: Date;
  values: number[];
  models: Record<string, number>;
};

const DayCells = memo(function DayCells({
  values,
  scale,
  rows,
  columns,
}: {
  values: number[];
  scale: number;
  rows: number;
  columns: number;
}) {
  const count = rows * columns;
  return Array.from({ length: count }, (_, i) => {
    const cell = (rows - 1 - Math.floor(i / columns)) * columns + (i % columns);
    let level = (cell * scale) / count;
    const paint = values.findIndex((n) => (level -= n) < 0);
    return <i key={i} className={paint < 0 ? "" : "paint" + paint} />;
  });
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

// Keep a single scale across strips, with one independent target per day.
export function Waffle({
  days,
  models,
  peak,
}: {
  days: Day[];
  models: string[];
  peak: number;
}) {
  const plot = useRef<HTMLDivElement>(null);
  const [width, resize] = useState(0);
  const [hover, show] = useState<number>();
  const [focus, move] = useState(0);
  useLayoutEffect(() => {
    const el = plot.current!;
    const measure = () => resize(el.clientWidth);
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    measure();
    return () => observer.disconnect();
  }, []);
  const range = days.length;
  const span = Math.min(range, width < 225 ? 10 : width < 450 ? 15 : 30);
  const stride = width / span;
  const gap = range === 7 ? 3 : 2;
  const gutter = range === 7 ? 10 : 5;
  const columns = Math.max(
    2,
    Math.floor((stride - gutter + gap) / (range === 7 ? 13 : 9)),
  );
  const size = Math.max(4, Math.floor((stride - gutter + gap) / columns) - gap);
  const rows = range === 90 ? 8 : range === 30 ? 20 : 16;
  const unit = Math.max(1, 10 ** Math.floor(Math.log10(Math.max(1, peak) / 4)));
  const scale = Math.ceil(Math.max(1, peak) / (4 * unit)) * 4 * unit;
  const date = (day: Day) =>
    day.date.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  return Array.from({ length: Math.ceil(range / span) }, (_, k) => {
    const start = k * span;
    const strip = days.slice(start, start + span);
    return (
      <div
        key={k}
        className="waffle grid gap-x-3 mt-3"
        style={{ gridTemplateColumns: "5ch minmax(0,1fr)" }}
      >
        <div className="flex flex-col justify-between text-right text-(color:--quiet) text-xs">
          {(range === 90 ? [4, 2, 0] : [4, 3, 2, 1, 0]).map((t) => (
            <span key={t} className="leading-none">
              {shortCount((scale * t) / 4)}
            </span>
          ))}
        </div>
        <div
          ref={k === 0 ? plot : undefined}
          className={"chart h-auto! gap-0! period" + range}
          onMouseLeave={() => show(undefined)}
        >
          {strip.map((day, j) => {
            const i = start + j;
            const active = hover === i;
            return (
              <div
                key={i}
                className="bar"
                role="img"
                tabIndex={i === focus ? 0 : -1}
                style={{
                  gridTemplateColumns: "repeat(" + columns + "," + size + "px)",
                  gridTemplateRows: "repeat(" + rows + "," + size + "px)",
                  gap,
                  justifyContent: "center",
                  background: active ? "var(--line)" : undefined,
                }}
                aria-label={
                  day.date.toDateString() +
                  " " +
                  shortCount(day.total) +
                  " tokens"
                }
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
                  const step: Record<string, number> = {
                    ArrowLeft: -1,
                    ArrowRight: 1,
                    ArrowUp: -span,
                    ArrowDown: span,
                    Home: -i,
                    End: range - i - 1,
                  };
                  if (!(e.key in step)) return;
                  e.preventDefault();
                  const bars = e.currentTarget
                    .closest(".daily")!
                    .querySelectorAll<HTMLElement>(".bar");
                  bars[
                    Math.max(0, Math.min(range - 1, i + step[e.key]))
                  ].focus();
                }}
              >
                <DayCells
                  values={day.values}
                  scale={scale}
                  rows={rows}
                  columns={columns}
                />
                {active && <DayTip day={day} models={models} />}
              </div>
            );
          })}
        </div>
        <div className="col-start-2 flex justify-between muted">
          <span>{date(strip[0])}</span>
          <span>{date(strip[Math.floor(span / 2)])}</span>
          <span>
            {start + span === range ? "Today" : date(strip[span - 1])}
          </span>
        </div>
      </div>
    );
  });
}
