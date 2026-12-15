import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Hash, ChevronDown } from "./icons";
import { label, rpc, type Data, type Model, type Pilot, type Provider } from "./api";
import { Item, Menu, under, type Point } from "./menu";
import { loop } from "./motion";
import { Effort, ModelPicker } from "./main";
import bots from "./bots.json";
import "./pages_v2.css";
// What the app shell draws before any page opens: page names, faces and a Pilot's model menu.
export const center = ["Control", "Machines", "Usage", "PRs", "Memory & Audit"];
export const customize = ["Connectors", "Plugins", "Skills", "Routines"];
export const pages = [
  "Activity",
  "Pilots",
  "Artifacts",
  ...center,
  ...customize,
];

// Presets keep the job short enough to fit on a card.
export const roles: { name: string; seat: string; role: string }[] = bots.roles;

// A Pilot's id is the first word of its name, lower case (the store's handle),
// so a preview can draw the mark the Pilot will wear before it exists.
export const handleOf = (name: string) =>
  name.trim().split(/\s+/)[0]?.toLowerCase() || "";

export type Mood = "idle" | "working" | "thinking" | "waiting" | "happy";
const WORKING = ["working", "reading", "writing", "searching", "handing_off"];
export function moodOf(state?: string): Exclude<Mood, "happy"> {
  if (state === "thinking") return "thinking";
  if (state && WORKING.includes(state)) return "working";
  if (state === "waiting" || state === "error") return "waiting";
  return "idle";
}

// Every mark of a Pilot shows what it does now, wherever it is drawn, and every
// one moves while its Pilot is busy: nothing caps them, since each loop is a
// transform the compositor runs. A Pilot that finishes (working or thinking,
// then idle or gone from the status) is happy for two hops, then rests.
export const HAPPY_MS = 1840;
let moods = new Map<string, Mood>();
const cheers = new Map<string, ReturnType<typeof setTimeout>>();
const watchers = new Set<() => void>();
function publish(next: Map<string, Mood>) {
  if (next.size === moods.size && [...next].every(([k, v]) => moods.get(k) === v)) return;
  moods = next;
  watchers.forEach((f) => f());
}
export function syncPilots(status: Data[] = []) {
  const live = new Map(status.map((s) => [String(s.id), moodOf(s.state)] as const));
  const next = new Map<string, Mood>();
  for (const id of new Set([...moods.keys(), ...live.keys()])) {
    const mood = live.get(id) || "idle";
    const was = moods.get(id);
    if (mood !== "idle") next.set(id, mood);
    else if (was === "working" || was === "thinking" || was === "happy") next.set(id, "happy");
  }
  for (const [id, timer] of cheers) {
    if (next.get(id) === "happy") continue;
    clearTimeout(timer);
    cheers.delete(id);
  }
  for (const [id, mood] of next) {
    if (mood !== "happy" || cheers.has(id)) continue;
    const done = () => {
      cheers.delete(id);
      const rest = new Map(moods);
      rest.delete(id);
      publish(rest);
    };
    cheers.set(id, setTimeout(done, HAPPY_MS));
  }
  publish(next);
}
export const moodFor = (id: string): Mood => moods.get(id) || "idle";
const watch = (f: () => void) => {
  watchers.add(f);
  return () => void watchers.delete(f);
};

function seed(id: string) {
  return Array.from(id).reduce(
    (a, b) => (Math.imul(a, 31) + b.charCodeAt(0)) >>> 0,
    0,
  );
}

// Eyes per mood on the 100 grid: open-bot-avatar's pill at scale 1.3, lids at
// 0.22 while working, round and looking up while it waits on the person.
function eyesOf(mood: Mood, y: number) {
  if (mood === "waiting") return [{ h: 6.4, y: y - 9 }, { h: 6.4, y: y - 9 }];
  if (mood === "working") return [{ h: 11.2, y: y - 4.05 }, { h: 11.2, y: y - 4.05 }];
  if (mood === "thinking") return [{ h: 7.2, y: y - 0.4 }, { h: 14.3, y: y - 7.15 }];
  return [{ h: 14.3, y: y - 7.15 }, { h: 14.3, y: y - 7.15 }];
}

// open-bot-avatar's moods as Web Animations (motion.ts, so reduced motion runs
// none and low power steps them): the body is the outer svg's transform, which
// the compositor runs, and the gaze is the eyes' group. Working hops side to
// side and darts its eyes; thinking sways and looks about; waiting holds its
// tilt and perks up now and then; happy hops twice, once. Each body pose keeps
// one function list (lift, tilt, squash) so poses blend cleanly.
type Move = { keyframes: Keyframe[]; ms: number };
const glide = "cubic-bezier(0.42, 0, 0.58, 1)";
const rise = "cubic-bezier(0.2, 0.7, 0.4, 1)";
const fall = "cubic-bezier(0.6, 0, 0.8, 0.4)";
const pose = (lift: number, tilt: number, sx = 1, sy = 1) =>
  "translateY(" + -lift + "%) rotate(" + tilt + "deg) scale(" + sx + ", " + sy + ")";
const at = (offset: number, transform: string, easing?: string): Keyframe => ({ offset, transform, easing });
const hops = (tilt: number, lift: number): Keyframe[] => [
  at(0, pose(0, 0), rise),
  at(0.12, pose(lift, -tilt, 0.97, 1.04), fall),
  at(0.25, pose(0, 0, 1.06, 0.92), rise),
  at(0.37, pose(lift / 3, 0, 0.99, 1.02), fall),
  at(0.5, pose(0, 0), rise),
  at(0.62, pose(lift, tilt, 0.97, 1.04), fall),
  at(0.75, pose(0, 0, 1.06, 0.92), rise),
  at(0.87, pose(lift / 3, 0, 0.99, 1.02), fall),
  at(1, pose(0, 0)),
];
const BODY: Partial<Record<Mood, Move>> = {
  working: { ms: 1240, keyframes: hops(4, 6) },
  thinking: {
    ms: 4100,
    keyframes: [at(0, pose(0, -3), glide), at(0.5, pose(1, 3), glide), at(1, pose(0, -3))],
  },
  waiting: {
    ms: 2600,
    keyframes: [
      at(0, pose(0, 6), rise),
      at(0.07, pose(6, 9, 0.98, 1.03), fall),
      at(0.15, pose(0, 6, 1.04, 0.95), glide),
      at(0.24, pose(0, 6)),
      at(1, pose(0, 6)),
    ],
  },
};
const HAPPY = hops(3, 14);
const GAZE: Partial<Record<Mood, Move>> = {
  working: {
    ms: 1100,
    keyframes: [
      at(0, "translate(0px, 0px)", rise),
      at(0.08, "translate(-4px, 0px)"),
      at(0.45, "translate(-4px, 0px)", rise),
      at(0.53, "translate(4px, 0px)"),
      at(0.9, "translate(4px, 0px)", rise),
      at(1, "translate(0px, 0px)"),
    ],
  },
  thinking: {
    ms: 7300,
    keyframes: [at(0, "translate(-3px, -3px)", glide), at(0.5, "translate(3px, -4px)", glide), at(1, "translate(-3px, -3px)")],
  },
};
const BLINK: Keyframe[] = [at(0, "scaleY(1)", glide), at(0.5, "scaleY(0.1)", glide), at(1, "scaleY(1)")];
const MOOD_MS = 420;
const reduced = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

// Runs a mark's mood. A change of mood blends from the pose the last one left
// over MOOD_MS, and the new loop starts once it has; a mark that mounts busy
// joins its loop at a point of its own, so a room of Pilots never moves in step.
// The eyes blink every three to five and a half seconds, one short animation
// each, so a resting Pilot costs nothing between blinks.
function useMood(svg: React.RefObject<SVGSVGElement | null>, id: string, mood: Mood) {
  const left = useRef<string>(undefined);
  useEffect(() => {
    const el = svg.current;
    if (!el) return;
    const look = el.querySelector(".botLook")!;
    const lids = el.querySelector(".botLids")!;
    const n = seed(id);
    // Ids a letter apart seed a step apart; murmur3's finalizer spreads them over the loop.
    let h = Math.imul(n ^ (n >>> 16), 0x85ebca6b);
    h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
    const spread = ((h ^ (h >>> 16)) >>> 0) / 4294967296;
    const phase = (ms: number) => -Math.floor(spread * ms);
    const calm = reduced();
    const from = left.current;
    left.current = undefined;
    if (from && !calm) el.animate([{ transform: from }, {}], { duration: MOOD_MS, easing: "cubic-bezier(0.22, 1, 0.36, 1)" });
    const after = from ? MOOD_MS : 0;
    const body = BODY[mood];
    const gaze = GAZE[mood];
    const stop = loop([
      ...(body ? [{ target: el, keyframes: body.keyframes, duration: body.ms, delay: after || phase(body.ms) }] : []),
      ...(gaze ? [{ target: look, keyframes: gaze.keyframes, duration: gaze.ms, delay: after || phase(gaze.ms) }] : []),
    ]);
    const cheer = mood === "happy" && !calm ? el.animate(HAPPY, { duration: HAPPY_MS, delay: after }) : undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let k = 0;
    const blink = () => {
      timer = setTimeout(() => {
        if (!document.hidden && !reduced()) lids.animate(BLINK, { duration: 190 });
        blink();
      }, 3000 + ((Math.floor(spread * 2500) + ++k * 997) % 2500));
    };
    if (mood !== "happy") blink();
    return () => {
      clearTimeout(timer);
      if (!calm) left.current = getComputedStyle(el).transform;
      stop();
      cheer?.cancel();
    };
  }, [id, mood]);
}

// A Pilot's mark. Its live mood comes from syncPilots unless `state` names one.
// Happy eyes are arcs; every other mood draws pills (eyesOf).
const marks = new Map<string, Data>();
export function syncMarks(pilots: Pilot[]) {
  marks.clear();
  for (const p of pilots) if ((p as Data).mark) marks.set(p.id, (p as Data).mark);
  watchers.forEach((f) => f());
}

export function profilePatch(pilot: Data, permission: string, mark?: Data) {
  const patch: Data = {};
  // Reapplying full autonomy also clears custom tool limits.
  if (permission && permission !== pilot.permission) patch.permission = permission;
  if (mark && mark !== pilot.mark) patch.mark = mark;
  return patch;
}

const colours = ["Blue", "Green", "Orange", "Amber", "Rose", "Cyan", "Moss", "Slate", "Navy", "Jade"];

function appearance(id: string, mark?: Data) {
  const n = seed(id);
  const shape = bots.shapes.find((s) => s.id === mark?.bot?.preset) || bots.shapes[n % bots.shapes.length];
  return { shape, colour: mark?.colour == null ? (n >>> 4) % 3 : mark.colour % colours.length };
}

export function PilotLook({ id, mark, change }: { id: string; mark?: Data; change: (mark: Data) => void }) {
  const { shape, colour } = appearance(id, mark);
  const base = mark || { family: "lines", lines: 3, angle: 0, seed: seed(id), colour, bot: { preset: shape.id } };
  return (
    <div className="pilotLook">
      <div role="group" aria-label="Pilot shape">
        <small>Shape</small>
        {bots.shapes.map((s) => {
          const next = { ...base, bot: { preset: s.id } };
          return <button key={s.id} type="button" aria-label={label(s.id)} title={label(s.id)}
            aria-pressed={shape === s} onClick={() => change(next)}>
            <Bot id={id} mark={next} state="idle" size={24} />
          </button>;
        })}
      </div>
      <div role="group" aria-label="Pilot color">
        <small>Color</small>
        {colours.map((name, i) => (
          <button key={i} type="button" aria-label={name + " color"} aria-pressed={colour === i}
            onClick={() => change({ ...base, colour: i })}>
            <i className={"bot color" + i} />
          </button>
        ))}
      </div>
    </div>
  );
}

export function Bot({ id, state, size, mark }: { id: string; state?: string; size?: number; mark?: Data }) {
  const saved = useSyncExternalStore(watch, () => marks.get(id), () => marks.get(id));
  const live = useSyncExternalStore(watch, () => moodFor(id), () => moodFor(id));
  const mood = state === undefined ? live : moodOf(state);
  const svg = useRef<SVGSVGElement>(null);
  useMood(svg, id, mood);
  const { shape, colour } = appearance(id, mark || saved);
  return (
    <svg
      ref={svg}
      className={"bot color" + colour}
      viewBox="0 0 100 100"
      data-mood={mood}
      style={size ? { ["--mark-size" as string]: size + "px" } : undefined}
      aria-hidden
    >
      <path fill="currentColor" d={shape.d} />
      <g className="botLook">
        <g className="botLids">
          {mood === "happy"
            ? [39, 61].map((x) => (
                <path
                  key={x}
                  className="botArc"
                  d={"M" + (x - 4.5) + " " + (shape.eye + 2) + " Q" + x + " " + (shape.eye - 6) + " " + (x + 4.5) + " " + (shape.eye + 2)}
                />
              ))
            : eyesOf(mood, shape.eye).map((e, i) => (
                <rect
                  key={i}
                  x={(i ? 61 : 39) - 2.6}
                  y={e.y}
                  width="5.2"
                  height={e.h}
                  rx="2.6"
                  fill="var(--bg)"
                />
              ))}
        </g>
      </g>
      {mood === "waiting" && <circle className="botCue" cx="88" cy="12" r="7" />}
    </svg>
  );
}

export function modelChoice(model: Model, effort?: string) {
  return {
    model: model.id,
    effort: effort && model.efforts.includes(effort) ? effort : model.recommended,
  };
}

export const modelLabel = (m?: Model) =>
  (m?.label || m?.name || m?.id || "").replace(/ \(default\)$/i, "");

// Effort labels matching the composer's top tiers.
export function effortName(levels: string[], effort: string) {
  if (levels.join() === "low,medium,high,xhigh,max") {
    if (effort === "xhigh") return "Max";
    if (effort === "max") return "Ultracode";
  }
  return effort === "xhigh" ? "X-high" : label(effort);
}

// cmdk's command score. cmdk loads the first time a list offers search, never
// with the launch chunk; useScore re-renders the list once it is in.
let score: ((text: string, query: string, aliases?: string[]) => number) | undefined;
let scoring: Promise<void> | undefined;
export const loadScore = () => (scoring ??= import("cmdk").then((m) => void (score = m.defaultFilter)));
export function useScore(on: boolean) {
  const [, ready] = useState(!!score);
  useEffect(() => {
    if (!on || score) return;
    let live = true;
    void loadScore().then(() => live && ready(true));
    return () => void (live = false);
  }, [on]);
}

// Items ranked by cmdk's command score for a query, best first: letters in
// order, word starts and the item's other words (an id, a role) count. An empty
// query, or one typed before cmdk is in, keeps the list's own order.
export function rank<T>(items: T[], query: string, words: (item: T) => string[]): T[] {
  const q = query.trim();
  if (!q || !score) return items;
  const by = score;
  return items
    .map((item) => {
      const [text, ...aliases] = words(item);
      return { item, score: by(text, q, aliases) };
    })
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score)
    .map((r) => r.item);
}

// A list longer than this gets a search field, ranked as cmdk ranks.
export const SEARCH_FROM = 7;

// A model and its effort as one choice. The list keeps open on a model pick and
// hands focus to the effort row under it, so one menu sets both. A provider with
// many models opens on a search field.
export function ModelEffortMenu({
  provider,
  model,
  effort,
  change,
  close,
  at,
  className,
}: {
  provider: Provider;
  model?: Model;
  effort?: string;
  change: (choice: { model: string; effort?: string }, done: boolean) => void;
  close: () => void;
  at?: Point;
  className: string;
}) {
  const levels = model?.efforts || [];
  const level = effort && levels.includes(effort) ? effort : model?.recommended || levels[0];
  const [query, find] = useState("");
  useScore(provider.models.length >= SEARCH_FROM);
  const [older, expand] = useState(false);
  const legacy = (m: Model) => provider.id.split("@")[0] === "claude" &&
    /(?:opus|sonnet|haiku|claude)[ -]4(?:[.-]|\b)/i.test(m.id + " " + modelLabel(m));
  const available = older || query.trim() ? provider.models : provider.models.filter(m => m === model || !legacy(m));
  const models = rank(available, query, (m) => [modelLabel(m) || m.id, m.id, m.name || ""]);
  return (
    <Menu label="Model and effort" keepOpenOnPick className={className} close={close} at={at}>
      <div className="menu-h">{provider.name}</div>
      {provider.models.length >= SEARCH_FROM && (
        <input
          type="search"
          className="menuSearch"
          placeholder="Search models"
          aria-label="Search models"
          value={query}
          onChange={(e) => find(e.target.value)}
        />
      )}
      {!models.length && <p className="menuEmpty">No model matches “{query.trim()}”</p>}
      {models.map((m) => (
        <Item
          key={m.id}
          label={m.label || m.name || m.id}
          current={m === model}
          onClick={() => change(modelChoice(m, level), m.efforts.length < 2)}
        />
      ))}
      {!query.trim() && provider.models.some(legacy) && (
        <Item label="Older Claude models" aria-expanded={older} onClick={() => expand(!older)} />
      )}
      {model && level && levels.length > 1 && (
        <div className="effortControl">
          <h4>Effort <b>{effortName(levels, level)}</b></h4>
          <Effort levels={levels} value={level} pick={(effort) => change({ model: model.id, effort }, false)} />
        </div>
      )}
    </Menu>
  );
}

// The model a Pilot runs: its stored id, else the provider's default.
export function modelOf(provider: Provider | undefined, id?: string) {
  const models = provider?.models || [];
  return models.find((m) => m.id === (id || "default")) || (!id ? models[0] : undefined);
}

// One pill for a Pilot's model and effort, in its details and its editor.
export function ModelEffort({
  provider,
  providers,
  model,
  effort,
  change,
  disabled,
}: {
  provider?: Provider;
  providers?: Provider[];
  model?: string;
  effort?: string;
  change: (choice: { model: string; effort?: string }, provider: Provider) => void;
  disabled?: boolean;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [at, show] = useState<Point>();
  const current = modelOf(provider, model);
  const levels = current?.efforts || [];
  const level = effort && levels.includes(effort) ? effort : current?.recommended || levels[0];
  return (
    <>
      <button
        ref={trigger}
        type="button"
        className="pill modelEffort"
        aria-label="Model and effort"
        aria-expanded={!!at}
        data-trigger
        disabled={disabled || !provider?.models.length}
        onClick={() => show(at ? undefined : under(trigger.current!))}
      >
        <b className="truncate">{modelLabel(current) || model || "Default model"}</b>
        {level && <span className="meLevel">{effortName(levels, level)}</span>}
        <ChevronDown className="muted size-3!" />
      </button>
      {at && provider && (providers && current ? (
        <ModelPicker
          provider={provider} providers={providers} model={current} effort={level || ""}
          at={at} close={() => show(undefined)}
          selectModel={(p, m, e) => change(modelChoice(m, e), p)}
        />
      ) : (
        <ModelEffortMenu
          provider={provider}
          model={current}
          effort={level}
          at={at}
          className="modelEffortMenu"
          close={() => show(undefined)}
          change={(choice, done) => {
            change(choice, provider);
            if (done) show(undefined);
          }}
        />
      ))}
    </>
  );
}

export function PilotModel({ pilot, provider, refresh, open, show }: {
  pilot: Pilot;
  provider: Provider;
  refresh: () => void;
  open: boolean;
  show: (on: boolean) => void;
}) {
  const current = modelOf(provider, pilot.model);
  const levels = current?.efforts || [];
  const level = pilot.effort && levels.includes(pilot.effort) ? pilot.effort : current?.recommended;
  async function save(choice: { model: string; effort?: string }) {
    if (choice.model === current?.id && choice.effort === level) return;
    await rpc("pilot", { id: pilot.id, draft: { ...pilot, ...choice } });
    refresh();
  }
  return (
    <>
      <button
        className="model"
        title={pilot.name + "’s model and effort"}
        aria-expanded={open}
        data-trigger
        onClick={() => show(!open)}
      >
        <b className="truncate">{modelLabel(current) || pilot.model || provider.name}</b>
        {level && <span className="meLevel">{effortName(levels, level)}</span>}
        <ChevronDown />
      </button>
      {open && (
        <ModelEffortMenu
          provider={provider}
          model={current}
          effort={level}
          className="pilotModels"
          close={() => show(false)}
          change={(choice, done) => {
            void save(choice);
            if (done) show(false);
          }}
        />
      )}
    </>
  );
}

// A channel's mark: a # on a quiet square, Round 18's 28 px row tile.
export function ChannelTile() {
  return (
    <span className="chTile" aria-hidden>
      <Hash />
    </span>
  );
}
