// The shared model picker, the single-provider default menu and the Run on menu's computer rows load after the first
// paint.
import { useEffect, useRef, useState } from "react";
import { effortLabel, modelLabels, olderModels, samePick, type Data, type Model, type Prefs, type Provider } from "./api";
import { ArrowLeft, Check, ChevronRight, Lightning, ModeGlyph, Reset, Ring, Star } from "./icons";
import { Item, Menu, type Mode, type Modes, type Point } from "./menu";
import { effortName, modelChoice, modelLabel, rank, SEARCH_FROM, useScore } from "./roster";
import { PlanLeft } from "./quota";
import { machineWord } from "./connect";
// A provider's permission modes by their own names, one slot each, in place of the effort slider. A pick is kept for
// the provider, so it is set once; Shift+Tab steps to the next mode, as it does in the CLIs.
export function ModeSlots({ access, current, pick, step }: {
  access: Modes;
  current: Mode;
  pick: (id: string) => void;
  step: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>("[aria-checked=true]")?.focus({ preventScroll: true });
  }, []);
  return (
    <div
      ref={ref}
      className="modeSlots"
      role="radiogroup"
      aria-label="Permissions"
      onKeyDown={(e) => {
        if (e.key !== "Tab" || !e.shiftKey) return;
        e.preventDefault();
        e.stopPropagation();
        step(access.modes[(access.modes.findIndex((m) => m.id === current.id) + 1) % access.modes.length].id);
      }}
    >
      {access.modes.map((m) => (
        <button
          key={m.id}
          type="button"
          className="item"
          role="radio"
          data-kind={m.kind}
          aria-checked={m.id === current.id}
          data-current={m.id === current.id || undefined}
          title={m.detail}
          onClick={() => pick(m.id)}
        >
          <ModeGlyph kind={m.kind} />
          <span className="itemText">
            <span className="truncate">{m.label}</span>
            <small className="truncate">{m.detail}</small>
          </span>
          {m.id === current.id && <Check className="itemCheck" />}
        </button>
      ))}
    </div>
  );
}
// The effort picker's head: effort's bolt with the permission mode in force beside it as one glyph, the level over
// the model's name (which opens the full list), and Reset to the recommended level. The glyph opens the provider's
// own modes in the picker's body.
export function PickHead({ level, model, mode, modes, showModes, list, reset, trigger }: {
  level: string;
  model: string;
  mode?: Mode;
  modes: boolean;
  showModes: (on: boolean) => void;
  list: () => void;
  reset?: () => void;
  trigger?: React.Ref<HTMLButtonElement>;
}) {
  return (
    <div className="pickHead">
      <span className="pickLead">
        <span className="pickIcon" aria-hidden>
          <Lightning />
        </span>
        {mode && (
          <button
            ref={trigger}
            type="button"
            className="pickMode"
            data-kind={mode.kind}
            aria-label={"Permissions: " + mode.label}
            aria-pressed={modes}
            title={mode.label + " (Shift+Tab)"}
            onClick={() => showModes(!modes)}
          >
            <ModeGlyph kind={mode.kind} />
          </button>
        )}
      </span>
      <div className="pickTitle">
        <b>{level}</b>
        <button className="pickModel" onClick={list}>
          <span className="truncate">{model}</span>
          <ChevronRight />
        </button>
      </div>
      <button className="pickReset" title="Back to the recommended effort" disabled={!reset} onClick={reset}>
        <Reset />
      </button>
    </div>
  );
}
// The speeds a model's CLI advertises, after Default (the CLI's own speed), each with what it does and costs.
export function Speeds({ speeds, value, pick }: {
  speeds: NonNullable<Model["speeds"]>;
  value: string;
  pick: (id: string) => void;
}) {
  const rows = [{ id: "", name: "Default", desc: "The CLI's own speed" }, ...speeds];
  return (
    <>
      <h4>Speed</h4>
      <div className="speedSlots" role="radiogroup" aria-label="Speed">
        {rows.map((s) => (
          <button
            key={s.id || "default"}
            type="button"
            className="item"
            role="radio"
            aria-checked={s.id === value}
            data-current={s.id === value || undefined}
            onClick={() => s.id !== value && pick(s.id)}
          >
            <span className="itemText">
              <span className="truncate">{s.name}</span>
              {s.desc && <small className="truncate">{s.desc}</small>}
            </span>
            {s.id === value && <Check className="itemCheck" />}
          </button>
        ))}
      </div>
    </>
  );
}
// The composer and Pilot editor share the picker. Only the composer changes account defaults and picks a speed.
export function ModelPicker({
  provider, providers, model, effort, selectModel, close, at, stars = [], save, sub, limits,
  mode, moding = false, showModes = () => {}, modeTrigger, children, speed = "", pickSpeed,
}: {
  provider?: Provider;
  providers: Provider[];
  model?: Model;
  effort: string;
  speed?: string;
  pickSpeed?: (id: string) => void;
  selectModel: (p: Provider, m: Model, effort?: string) => void;
  close: () => void;
  at?: Point;
  stars?: string[];
  save?: (patch: Partial<Prefs>) => void;
  sub?: (id: string) => Data | undefined;
  // This computer's plan readings; left out when the thread runs on another computer, whose plans these are not.
  limits?: Data[];
  mode?: Mode;
  moding?: boolean;
  showModes?: (on: boolean) => void;
  modeTrigger?: React.Ref<HTMLButtonElement>;
  children?: React.ReactNode;
}) {
  const [listing, list] = useState(false);
  const [olderOpen, openOlder] = useState<string[]>([]);
  function modelRow(p: Provider, m: Model) {
    const key = p.id + "/" + m.id,
      star = stars.includes(key);
    const current = samePick(provider, model, p, m);
    return (
      <div className="flex modelRow" key={key}>
        <button
          className="grow"
          data-current={current || undefined}
          onClick={() => {
            if (!current) selectModel(p, m);
            list(false);
          }}
        >
          <span className="truncate">{modelLabels(p.models).get(m.id) || m.name}</span>
          {current && <Check />}
        </button>
        {save && <button
          aria-pressed={star}
          title="Favorite model"
          onClick={() =>
            save({
              stars: star
                ? stars.filter((k) => k !== key)
                : [...stars, key],
            })
          }
        >
          <Star />
        </button>}
      </div>
    );
  }
  return (
    <Menu label="Model" keepOpenOnPick className="picker" at={at} close={close}>
      <div className="pickBody">
        {listing || !provider || !model ? (
          <>
            <div className="pickBar">
              {provider && model && <button autoFocus title="Back to effort" onClick={() => list(false)}>
                <ArrowLeft />
              </button>}
              <b>Select model</b>
            </div>
            <div className="scroll pickList">
              {stars.length > 0 && <h4>Favorites</h4>}
              {providers.flatMap((p) =>
                p.models
                  .filter((m) => stars.includes(p.id + "/" + m.id))
                  .map((m) => modelRow(p, m)),
              )}
              {providers.filter((p) => p.models.length).map((p) => {
                const old = olderModels(p.models);
                const rest = p.models.filter((m) => !stars.includes(p.id + "/" + m.id));
                const shown = olderOpen.includes(p.id) || (provider?.id === p.id && !!model && old.has(model.id));
                const account = sub?.(p.id);
                return (
                  <section key={p.id} className="pickProvider">
                    <h4>
                      {p.name}
                      <small>{account?.plan || account?.name || p.plan}</small>
                      {limits && <PlanLeft provider={p.id} plans={limits.filter((a) =>
                        a.provider === p.id && (!account?.id || a.account_id === account.id))} />}
                    </h4>
                    {rest.filter((m) => !old.has(m.id)).map((m) => modelRow(p, m))}
                    {rest.some((m) => old.has(m.id)) && (
                      <>
                        <button type="button" className="olderToggle" aria-expanded={shown}
                          onClick={() => openOlder(shown ? olderOpen.filter((id) => id !== p.id) : [...olderOpen, p.id])}>
                          <ChevronRight className="caret" />
                          Older models
                        </button>
                        {shown && rest.filter((m) => old.has(m.id)).map((m) => modelRow(p, m))}
                      </>
                    )}
                  </section>
                );
              })}
            </div>
          </>
        ) : (
          <>
            <PickHead
              level={effort ? effortLabel(effort) : "Model"}
              model={(model.label || model.name || model.id).replace(/ \(default\)$/i, "")}
              mode={mode}
              modes={moding}
              showModes={showModes}
              list={() => list(true)}
              reset={!model?.recommended || effort === model.recommended
                ? undefined
                : () => selectModel(provider, model, model.recommended)}
              trigger={modeTrigger}
            />
            {children ? children : (model?.efforts.length ?? 0) > 1 && (
              <Effort levels={model.efforts} value={effort} pick={(e) => selectModel(provider, model, e)} />
            )}
            {!children && pickSpeed && !!model.speeds?.length && (
              <Speeds speeds={model.speeds} value={speed} pick={pickSpeed} />
            )}
          </>
        )}
      </div>
    </Menu>
  );
}
// Where a press at `x` falls on an effort track (`left`, `width`) of `n` stops, as a fractional stop: the knob's centre
// rests half a knob (theme.css --knob-size) in from each end, so the stops are read from there.
export function effortStop(x: number, left: number, width: number, knob: number, n: number) {
  const edge = knob / 2;
  return Math.min(1, Math.max(0, (x - left - edge) / (width - 2 * edge))) * (n - 1);
}
type EffortTrack = {
  getBoundingClientRect(): { left: number; width: number };
  style: { setProperty(name: string, value: string): void };
  toggleAttribute(name: string, on: boolean): unknown;
};
// How far past the midpoint between two stops the pointer goes before the lit stop changes, in stops.
const EFFORT_HYSTERESIS = 0.1;
// The knob's lag behind the pointer while dragged (an exponential ease's time constant, in ms).
const EFFORT_FOLLOW = 50;
// A drag of the effort knob, kept off layout and off React: the track is measured once when pressed, a move only aims,
// and once a frame the knob eases toward the pointer by --i on the track (the knob and fill slide on the compositor,
// with data-drag turning their CSS glide off meanwhile). `near` hears the lit stop when it changes. Let go, the knob
// glides onto that stop.
export function effortDrag(
  near: (stop: number | undefined) => void,
  frame: (f: (t: number) => void) => unknown = (f) => requestAnimationFrame(f),
) {
  type Held = {
    el: EffortTrack; left: number; width: number; knob: number; n: number;
    to: number; i: number; stop: number; still: boolean; last?: number; queued?: boolean;
  };
  let held: Held | undefined;
  const step = (h: Held) => (t: number) => {
    h.queued = false;
    if (held !== h) return;
    const dt = h.last === undefined ? 1000 / 60 : Math.max(0, t - h.last);
    h.last = t;
    h.i = h.still || Math.abs(h.to - h.i) < 0.002 ? h.to : h.to + (h.i - h.to) * Math.exp(-dt / EFFORT_FOLLOW);
    h.el.style.setProperty("--i", String(h.i));
    if (h.i !== h.to) queue(h);
  };
  const queue = (h: Held) => {
    if (h.queued) return;
    h.queued = true;
    frame(step(h));
  };
  const aim = (h: Held, x: number) => {
    h.to = effortStop(x, h.left, h.width, h.knob, h.n);
    if (Math.abs(h.to - h.stop) > 0.5 + EFFORT_HYSTERESIS) near((h.stop = Math.round(h.to)));
    if (!h.queued && h.i === h.to) return;
    if (!h.queued) h.last = undefined;
    queue(h);
  };
  const end = (h: Held, i: number) => {
    held = undefined;
    h.el.style.setProperty("--i", String(i));
    h.el.toggleAttribute("data-drag", false);
    near(undefined);
  };
  return {
    // `from` is the level the knob rests on; `still` (reduced motion) puts the knob on the pointer with no ease.
    down(el: EffortTrack, x: number, n: number, knob: number, from: number, still = false) {
      const r = el.getBoundingClientRect();
      held = { el, left: r.left, width: r.width, knob, n, to: from, i: from, stop: from, still };
      el.toggleAttribute("data-drag", true);
      aim(held, x);
    },
    move(x: number) {
      if (held) aim(held, x);
    },
    up() {
      if (!held) return;
      const stop = held.stop;
      end(held, stop);
      return stop;
    },
    cancel(at: number) {
      if (held) end(held, at);
    },
  };
}
// The stop a key moves the effort slider to from `at`, of `n`; undefined for any other key.
export function effortKey(key: string, at: number, n: number): number | undefined {
  return ({
    ArrowRight: Math.min(n - 1, at + 1),
    ArrowUp: Math.min(n - 1, at + 1),
    ArrowLeft: Math.max(0, at - 1),
    ArrowDown: Math.max(0, at - 1),
    Home: 0,
    End: n - 1,
  } as Record<string, number>)[key];
}
// Effort as a slider: one stop per level, a knob that drags between them, arrows and Home/End from the keyboard.
// Each stop is a radio, so the level is said and picked the same way a row of buttons was.
export function Effort({ levels, value, pick }: { levels: string[]; value: string; pick: (e: string) => void }) {
  const at = Math.max(0, levels.indexOf(value));
  // While dragged the knob eases after the pointer between stops (effortDrag sets --i and data-drag itself, so React's
  // --i stays the level's) and `held` is the lit stop; let go, it glides onto that stop.
  const [held, hold] = useState<number>();
  const drag = useRef<ReturnType<typeof effortDrag>>(undefined);
  drag.current ??= effortDrag(hold);
  const near = held ?? at;
  return (
    <div
      className="effortTrack"
      role="radiogroup"
      aria-label="Effort"
      style={{ "--i": at, "--n": levels.length } as React.CSSProperties}
      onPointerDown={(e) => {
        if (e.button) return;
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        const knob = parseFloat(getComputedStyle(el).getPropertyValue("--knob-size")) || 0;
        drag.current!.down(el, e.clientX, levels.length, knob, at, matchMedia("(prefers-reduced-motion: reduce)").matches);
      }}
      onPointerMove={(e) => drag.current!.move(e.clientX)}
      onPointerUp={() => {
        const stop = drag.current!.up();
        if (stop !== undefined && levels[stop] !== value) pick(levels[stop]);
      }}
      onPointerCancel={() => drag.current!.cancel(at)}
      onKeyDown={(e) => {
        const next = effortKey(e.key, at, levels.length);
        if (next === undefined) return;
        e.preventDefault();
        e.stopPropagation();
        e.currentTarget.querySelectorAll("button")[next].focus();
        if (next !== at) pick(levels[next]);
      }}
    >
      <span className="fill" aria-hidden><i /></span>
      {levels.map((l, i) => (
        <button
          key={l}
          type="button"
          role="radio"
          aria-checked={l === value}
          aria-label={effortLabel(l)}
          tabIndex={l === value ? 0 : -1}
          data-on={i <= near || undefined}
        />
      ))}
      <span className="knob" aria-hidden />
    </div>
  );
}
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

// Memory in GB to a tenth, a whole number without its ".0".
const gb = (mb: number) => String(Math.round(mb / 102.4) / 10);

/** A computer in the Run on menu: whether it is online, what runs there now (a Ring and the first thread's title), and
 *  how much of its memory is in use, a neutral bar under the reading that turns amber past 85%. A row that must say
 *  which checkout, or why it cannot be chosen, says that in place of its state. An offline computer stays listed,
 *  dimmed, and cannot be chosen; it shows no reading, nor does one that never sent its memory. `live` lets the Ring
 *  move, for at most three rows in view. */
export function ComputerRow({ machine, live = false, now = Date.now(), hint, disabled, ...item }:
  React.ComponentProps<typeof Item> & { machine?: Data; live?: boolean; now?: number }) {
  const online = !!machine?.this || !!machine?.online;
  const runs: Data[] | undefined = machine?.running;
  // 0 is unknown for either: no reading.
  const free = Number(machine?.capabilities?.ram_free_mb) || 0;
  const total = free > 0 ? Number(machine?.capabilities?.ram_total_mb) || 0 : 0;
  const used = Math.max(0, total - free);
  const share = total > 0 ? used / total : 0;
  const warn = share > 0.85;
  return (
    <Item {...item} disabled={disabled || !online} hint={hint ?? (
      <span className="computerLine">
        <span className={online ? "computerState online" : "computerState"}>
          {online ? "Online" : machineWord({ online: false, seen_at: machine?.seen_at, ...machine?.connection }, now).word}
        </span>
        {online && runs && (runs.length ? (
          <span className="computerRun">
            <Ring still={!live || runs[0].status !== "Working"} />
            <span className="truncate">{runs[0].title}</span>
            {runs.length > 1 && <span>+{runs.length - 1}</span>}
          </span>
        ) : <span>Nothing running</span>)}
      </span>
    )} aside={online && total > 0 && (
      <span className="computerMemory" title={"Memory in use" + (warn ? ", nearly full" : "")} data-warn={warn || undefined}>
        <span>{gb(used) + " of " + gb(total) + " GB"}</span>
        <span className="memoryBar" style={{ "--fill": Math.round(share * 1000) / 1000 } as React.CSSProperties}><i /></span>
      </span>
    )} />
  );
}
