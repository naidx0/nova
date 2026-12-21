import { useLayoutEffect, useRef, useState } from "react";
import pricing from "../../crates/seq-usage/src/pricing.json";
import data from "./model_scores.json";
import { label } from "./api";
import { shortCount } from "./message";

type Price = { input: number; output: number };
type Score = { name: string; score: number; low?: number; high?: number };
export type FrontierPoint = Score & {
  id: string;
  /** Dollars per million tokens, blended. */
  price: number;
  rates: Price;
  tokens: number;
  /** No other model is both as cheap and as capable. */
  frontier: boolean;
};

const [source] = data.datasets;
const PRICES: Record<string, Price> = pricing.models;
const SCORES: Record<string, Score> = source.scores;

/** The id a log's model name is priced under: the engine's own rule (`pricing::price` in seq-usage), never a guess. */
export const priceKey = (id: string) =>
  id.split("/").pop()!.trim().replace(/\[1m\]$/, "").trimEnd().replace(/-\d{8}$/, "").replace(/-latest$/, "");

/** Every model with a list price and a published score, cheapest first, with the person's tokens on their own; the
 * models they used that lack either are `left`. */
export function frontierModel(models: { id: string; tokens: number }[], prices = PRICES, scores = SCORES) {
  const tokens = new Map<string, number>();
  for (const m of models) if (m.tokens > 0) tokens.set(priceKey(m.id), (tokens.get(priceKey(m.id)) ?? 0) + m.tokens);
  const placed = Object.keys(scores)
    .filter((id) => Object.hasOwn(prices, id))
    .map((id) => {
      const { input, output } = prices[id];
      return { ...scores[id], id, price: (3 * input + output) / 4, rates: { input, output }, tokens: tokens.get(id) ?? 0 };
    })
    .filter((p) => p.price > 0 && Number.isFinite(p.price) && Number.isFinite(p.score));
  const points: FrontierPoint[] = placed
    .map((p) => ({
      ...p,
      frontier: !placed.some((q) => q.price <= p.price && q.score >= p.score && (q.price < p.price || q.score > p.score)),
    }))
    .sort((a, b) => a.price - b.price || b.score - a.score);
  const left = [...tokens.keys()].filter((id) => !points.some((p) => p.id === id));
  return { points, used: tokens.size, left };
}

type Box = { x: number; y: number; w: number; h: number };
type Label = Box & { text: string; lead: boolean; side: "left" | "right" | "center" };
export type Mark = FrontierPoint & { x: number; y: number; size: number; label?: Label };

const DOT = 6;
const TIP = 216;
const LINE = 16;
const over = (a: Box, b: Box) =>
  Math.max(0, Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x)) * Math.max(0, Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y));
const around = (m: { x: number; y: number }, d: number): Box => ({ x: m.x - d / 2, y: m.y - d / 2, w: d, h: d });

/** Where everything goes at one width. The axes hold every scored model, so they stay put when the period changes. */
export function arrange(points: FrontierPoint[], width: number) {
  const narrow = width < 560;
  const plot = { left: 32, right: width - 16, top: 32, bottom: narrow ? 320 : 380 };
  const cost = points.map((p) => Math.log10(p.price)), score = points.map((p) => p.score);
  const x0 = Math.min(...cost) - 0.12, x1 = Math.max(...cost) + 0.12;
  const y0 = Math.min(...score) - 3, y1 = Math.max(...score) + 3;
  const xOf = (price: number) => Math.round(plot.left + ((Math.log10(price) - x0) / (x1 - x0)) * (plot.right - plot.left));
  const yOf = (s: number) => Math.round(plot.bottom - ((s - y0) / (y1 - y0)) * (plot.bottom - plot.top));
  const lead = Math.max(1, ...points.map((p) => p.tokens));
  const most = narrow ? 44 : 64;
  const marks: Mark[] = points.map((p) => ({
    ...p,
    x: xOf(p.price),
    y: yOf(p.score),
    size: p.tokens ? Math.max(14, most * Math.sqrt(p.tokens / lead)) : DOT,
  }));

  // Stepped: between two of its models, the cheaper one is still the best that price buys.
  const best = marks.filter((m) => m.frontier);
  const path = best.map((m, i) => (i ? `H${m.x}V${m.y}` : `M${m.x} ${m.y}`)).join("");
  const line = best.slice(1).flatMap((m, i): Box[] => [
    { x: best[i].x, y: best[i].y - 2, w: m.x - best[i].x, h: 4 },
    { x: m.x - 2, y: m.y, w: 4, h: best[i].y - m.y },
  ]);

  // The person's own names first, the most used first, then the frontier's where there is room to spare. A name with
  // nowhere free is left to the mark's details and the table.
  const placed: Label[] = [];
  const own = marks.filter((m) => m.tokens).sort((a, b) => b.tokens - a.tokens);
  for (const m of [...own, ...marks.filter((m) => !m.tokens && m.frontier)]) {
    const text = m.name.replace(/^Claude /, "");
    const w = Math.ceil(text.length * 6.6) + 4;
    const r = m.size / 2 + 4;
    const spots: [number, number][] = [[r, -8], [-r - w, -8], [-w / 2, -r - LINE], [-w / 2, r]];
    for (let step = LINE; step <= 8 * LINE; step += LINE / 2)
      for (const dy of [-step, step]) spots.push([r + 6, dy - 8], [-r - 6 - w, dy - 8], [-w / 2, dy - 8]);
    let pick: Label | undefined, least = Infinity;
    spots.forEach(([dx, dy], i) => {
      const box = { x: m.x + dx, y: m.y + dy, w, h: LINE, text, lead: i > 3,
        side: dx === -w / 2 ? "center" as const : dx > 0 ? "left" as const : "right" as const };
      if (box.x < plot.left || box.x + w > width || box.y < 0 || box.y + LINE > plot.bottom) return;
      if (placed.some((l) => over(box, l))) return;
      const cost =
        marks.reduce((s, o) => s + (o.tokens ? 10 * over(box, around(o, 14)) + 0.5 * over(box, around(o, o.size)) : 4 * over(box, around(o, DOT))), 0) +
        line.reduce((s, l) => s + 2 * over(box, l), 0) +
        i * 4;
      if (cost < least) [pick, least] = [box, cost];
    });
    if (!pick || (!m.tokens && (pick.lead || least > 16))) continue;
    placed.push(pick);
    m.label = pick;
  }

  const ticks = (narrow ? [0.2, 1, 5, 20, 100] : [0.1, 0.2, 0.5, 1, 2, 5, 10, 20, 50, 100])
    .map((v) => ({ v, x: xOf(v) }))
    .filter((t) => t.x >= plot.left && t.x <= plot.right);
  const rows = [];
  for (let v = Math.ceil(y0 / 10) * 10; v <= y1; v += 10) rows.push({ v, y: yOf(v) });
  return { marks, plot, ticks, rows, path };
}

const usd = (n: number) => "$" + (n < 0.1 ? n.toFixed(3) : n.toFixed(2)).replace(/(\.\d\d)0$/, "$1");
const provider = (id: string) => (id.startsWith("claude-") ? "claude" : id.startsWith("gpt-") ? "codex" : "other");
const day = (iso: string) =>
  new Date(iso).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
const used = (p: FrontierPoint) => (p.tokens ? shortCount(p.tokens) + " tokens" : "Not used");

function Tip({ mark, width }: { mark: Mark; width: number }) {
  const gap = mark.size / 2 + 10;
  const right = mark.x < width / 2;
  // Beside the mark where a side has room for it, else under or over it.
  const beside = (right ? width - mark.x : mark.x) - gap >= TIP;
  const low = mark.y > 200;
  const place = beside
    ? { top: Math.max(96, mark.y), translate: "0 -50%", ...(right ? { left: mark.x + gap } : { right: width - mark.x + gap }) }
    : { top: low ? mark.y - gap : mark.y + gap, translate: low ? "0 -100%" : "0", left: Math.max(0, Math.min(width - TIP, mark.x - TIP / 2)) };
  return (
    <div role="tooltip" className="tooltip frontTip" style={{ width: TIP, ...place }}>
      <b>{mark.name}</b>
      <dl>
        <dt>Score</dt>
        <dd>{mark.score.toFixed(1)}</dd>
        {mark.low !== undefined && mark.high !== undefined && (
          <><dt>Likely range</dt><dd>{mark.low.toFixed(1)} to {mark.high.toFixed(1)}</dd></>
        )}
        <dt>List price</dt>
        <dd>{usd(mark.price)}</dd>
        <dt>Input / output</dt>
        <dd>{usd(mark.rates.input)} / {usd(mark.rates.output)}</dd>
        <dt>Your use</dt>
        <dd>{used(mark)}</dd>
      </dl>
      {mark.frontier && <small>On the frontier</small>}
    </div>
  );
}

function Plot({ points, period }: { points: FrontierPoint[]; period: string }) {
  const box = useRef<HTMLDivElement>(null);
  const [width, measure] = useState(900);
  const [shown, show] = useState<string>();
  const [stop, move] = useState<string>();
  useLayoutEffect(() => {
    const read = () => measure((w) => Math.round(box.current!.clientWidth) || w);
    read();
    const watch = new ResizeObserver(read);
    watch.observe(box.current!);
    return () => watch.disconnect();
  }, []);
  const { marks, plot, ticks, rows, path } = arrange(points, width);
  const most = marks.reduce((a, b) => (b.tokens > a.tokens ? b : a));
  const at = marks.some((m) => m.id === stop) ? stop : most.id;
  const open = marks.find((m) => m.id === shown);
  // The nearest mark answers, so a small dot beside a large one is still easy to reach.
  const point = (e: React.PointerEvent<HTMLDivElement>) => {
    const from = e.currentTarget.getBoundingClientRect();
    const far = (m: Mark) => Math.hypot(m.x - (e.clientX - from.left), m.y - (e.clientY - from.top));
    const near = marks.reduce((a, b) => (far(b) < far(a) ? b : a));
    show(far(near) <= Math.max(20, near.size / 2) ? near.id : undefined);
  };
  return (
    <div
      ref={box}
      className="frontPlot"
      role="group"
      aria-label={"Score against list price, " + period + ". A table of your models follows."}
      style={{ height: plot.bottom + 28 }}
      onPointerMove={point}
      onPointerDown={point}
      onPointerLeave={() => show(undefined)}
    >
      <svg aria-hidden="true" style={{ width, height: plot.bottom + 28 }}>
        <text x={0} y={12}>{source.name}</text>
        {rows.map((r) => (
          <g key={r.v}>
            <path className="frontRule" d={`M${plot.left} ${r.y + 0.5}H${plot.right}`} />
            <text x={plot.left - 8} y={r.y + 4} textAnchor="end">{r.v}</text>
          </g>
        ))}
        {ticks.map((t) => (
          <text key={t.v} x={t.x} y={plot.bottom + 20} textAnchor="middle">{"$" + t.v}</text>
        ))}
        <path className="frontLine" d={path} />
        {marks.map((m) => m.label?.lead && (
          <path key={m.id} className="frontLead"
            d={`M${m.x} ${m.y}L${Math.max(m.label.x, Math.min(m.x, m.label.x + m.label.w))} ${m.label.y + (m.label.y < m.y ? LINE : 0)}`} />
        ))}
      </svg>
      {marks.map((m, i) => (
        <div
          key={m.id}
          className="frontMark usageInk"
          data-provider={provider(m.id)}
          data-own={m.tokens > 0 || undefined}
          data-active={m.id === shown || undefined}
          role="img"
          tabIndex={m.id === at ? 0 : -1}
          aria-label={`${m.name}: score ${m.score.toFixed(1)}, ${usd(m.price)} per million tokens, ${used(m)}${m.frontier ? ", on the frontier" : ""}`}
          style={{ left: m.x, top: m.y, width: m.size, height: m.size,
            zIndex: m.tokens ? 1 + marks.filter((o) => o.size > m.size).length : 0 }}
          onFocus={() => {
            move(m.id);
            show(m.id);
          }}
          onBlur={() => show(undefined)}
          onKeyDown={(e) => {
            if (e.key === "Escape") return show(undefined);
            const to = { ArrowLeft: i - 1, ArrowRight: i + 1, Home: 0, End: marks.length - 1 }[e.key];
            if (to === undefined) return;
            e.preventDefault();
            box.current!.querySelectorAll<HTMLElement>(".frontMark")[Math.max(0, Math.min(marks.length - 1, to))].focus();
          }}
        >
          {m.tokens > 0 && <i className="grain" />}
        </div>
      ))}
      {marks.map((m) => m.label && (
        <span key={m.id} aria-hidden="true" className="frontName" data-own={m.tokens > 0 || undefined}
          style={{ left: m.label.x, top: m.label.y, width: m.label.w, textAlign: m.label.side }}>
          {m.label.text}
        </span>
      ))}
      {open && <Tip mark={open} width={width} />}
    </div>
  );
}

/** How capable each model is against its list price, the person's own sized by the tokens they ran through it. */
export function Frontier({ models, period }: { models: { id: string; tokens: number }[]; period: string }) {
  const { points, used: count, left } = frontierModel(models);
  const own = points.filter((p) => p.tokens).sort((a, b) => b.tokens - a.tokens);
  const link = (url: string, text: string) => (
    <button type="button" className="frontLink" title={url} onClick={() => void window.nova.openExternal(url)}>{text}</button>
  );
  return (
    <section className="frontier" aria-label="Capability and price">
      <div className="line mt-6">
        <h3 className="m-0!">Capability and price</h3>
        <span className="muted">List prices, not your bill</span>
      </div>
      {own.length > 0 && (
        <>
          <div className="legend">
            {[...new Set(own.map((p) => provider(p.id)))].map((id) => (
              <span key={id}><i className="grain frontKey usageInk" data-provider={id} />{label(id)}</span>
            ))}
            <span><i className="frontKeyDot" />Not used</span>
            <span><i className="frontKeyLine" />Best score for the price</span>
            <span>Size is your tokens, {period}</span>
          </div>
          <Plot points={points} period={period} />
          <p className="frontAxis">API list price per million tokens, 3 parts input, 1 part output, log scale</p>
          <table className="sr-only">
            <caption>Your models, {period}</caption>
            <thead><tr><th>Model</th><th>Score</th><th>Blended list price</th><th>Tokens</th><th>On the frontier</th></tr></thead>
            <tbody>
              {own.map((p) => (
                <tr key={p.id}>
                  <th scope="row">{p.name}</th><td>{p.score.toFixed(1)}</td><td>{usd(p.price)}</td>
                  <td>{shortCount(p.tokens)}</td><td>{p.frontier ? "Yes" : "No"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      {!count && <p>No model usage in {period}.</p>}
      {left.length > 0 && (
        <div className="frontNote">
          {left.length} of your {count} {count === 1 ? "model" : "models"} not shown, with no list price or no score here:{" "}
          {left.slice(0, 3).join(", ")}{left.length > 3 && " and " + (left.length - 3) + " more"}
        </div>
      )}
      {own.length > 0 && (
        <div className="frontNote">
          Scores: {link(source.url, source.name)} by {source.publisher}, {link(source.license_url, source.license)}, as of {day(source.as_of)}.
          Prices as of {day(pricing.snapshot)}; long prompts can cost more.
        </div>
      )}
    </section>
  );
}
