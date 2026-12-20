import { Suspense, lazy, useEffect, useRef, useState } from "react";
import { Hash, ChevronDown } from "./icons";
import { effortLabel, label, removedProvider, rpc, visibleProviders, type Data, type Model, type Pilot, type Provider } from "./api";

// The menu itself draws only once it is opened, so it loads with the model picker (picker.tsx) after the first paint.
const ModelPicker = lazy(() => import("./picker").then((m) => ({ default: m.ModelPicker })));
export const center = ["Control", "Machines", "Usage", "PRs", "Memory & Audit"];
export const customize = ["Connectors", "Plugins", "Skills", "Routines"];
export const pages = [
  "Activity",
  "Pilots",
  "Artifacts",
  ...center,
  ...customize,
];

export const marks = new Map<string, Data>();
export function syncMarks(pilots: Pilot[]) {
  marks.clear();
  for (const p of pilots) if ((p as Data).mark) marks.set(p.id, (p as Data).mark);
  markWatchers.forEach((f) => f());
}

const markWatchers = new Set<() => void>();
export const watchMarks = (f: () => void) => {
  markWatchers.add(f);
  return () => void markWatchers.delete(f);
};

export function modelChoice(model: Model, effort?: string) {
  return {
    model: model.id,
    effort: effort && model.efforts.includes(effort) ? effort : model.recommended,
  };
}

export const modelLabel = (m?: Model) =>
  (m?.label || m?.name || m?.id || "").replace(/ \(default\)$/i, "");

export const effortName = (levels: string[], effort: string) =>
  levels.includes(effort) ? effortLabel(effort) : "Default";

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

// The model a Pilot runs: its stored id, else the provider's default.
export function modelOf(provider: Provider | undefined, id?: string) {
  const models = provider?.models || [];
  return models.find((m) => m.id === (id || "default")) || (!id ? models[0] : undefined);
}

// A Pilot's direct message works in one folder: the one chosen for it (on its page, or sent with a message), else Nova
// Workspace. Its composer says which, so a folder is never assumed and then dropped.
export function pilotPlaceholder(name: string, folder?: string | null) {
  return "Message " + name + " in " + pilotFolderName(folder);
}
export const pilotFolderName = (folder?: string | null) => folder?.split(/[\\/]/).filter(Boolean).at(-1) || "Nova Workspace";

// A removed assignment opens the list of alternatives, never its effort controls.
export function assignedProvider(providers: Provider[], agent: string, hidden?: string[]) {
  return hidden?.includes(removedProvider(agent)) ? undefined : providers.find(p => p.id === agent);
}

export function pilotProviders(providers: Provider[], machines: Data[], hidden?: string[]) {
  const local = machines.find(m => m.this)?.providers || [];
  return visibleProviders(providers, hidden).filter(p => p.models.length && local.some((cli: Data) => cli.id === p.id));
}

// The slider follows the last pick immediately. Write one draft at a time and keep
// showing the latest choice until the refreshed Pilot confirms it.
export function usePilotChoice(pilot: Pilot, provider: Provider | undefined, refresh: () => void) {
  type Choice = { provider: Provider; model: string; effort?: string };
  const [pending, setPending] = useState<Choice>();
  const [saving, setSaving] = useState(false);
  const latest = useRef<Choice>(undefined);
  useEffect(() => {
    if (!saving && pending && pending.provider.id === pilot.agent && pending.model === pilot.model &&
        (pending.effort || "") === (pilot.effort || "")) setPending(undefined);
  }, [saving, pending, pilot]);

  async function change(choice: Omit<Choice, "provider">, p: Provider) {
    const busy = !!latest.current;
    latest.current = { ...choice, provider: p };
    setPending(latest.current);
    if (busy) return;
    setSaving(true);
    try {
      while (latest.current) {
        const next: Choice = latest.current;
        const draft = { ...pilot, agent: next.provider.id, model: next.model, effort: next.effort };
        await rpc("pilot", { id: pilot.id, draft });
        if (latest.current === next) latest.current = undefined;
      }
    } catch (err) {
      latest.current = undefined;
      setPending(undefined);
      throw err;
    } finally {
      setSaving(false);
      refresh();
    }
  }
  return { ...(pending || { provider, model: pilot.model, effort: pilot.effort }), saving, change };
}

export function PilotModel({ pilot, provider, providers, refresh, open, show }: {
  pilot: Pilot;
  provider?: Provider;
  providers: Provider[];
  refresh: () => void;
  open: boolean;
  show: (on: boolean) => void;
}) {
  const pick = usePilotChoice(pilot, provider, refresh);
  const current = modelOf(pick.provider, pick.model);
  const levels = current?.efforts || [];
  const level = pick.effort && levels.includes(pick.effort) ? pick.effort : current?.recommended || levels[0];
  return (
    <>
      <button
        className="model"
        title={pilot.name + "’s model and effort"}
        disabled={!providers.length}
        aria-expanded={open}
        data-trigger
        onClick={() => show(!open)}
      >
        <b className="truncate">{pick.provider ? modelLabel(current) || pilot.model || pick.provider.name : "Select model"}</b>
        {level && <span className="meLevel">{effortName(levels, level)}</span>}
        <ChevronDown />
      </button>
      {open && (
        <Suspense fallback={null}>
          <ModelPicker
            provider={pick.provider}
            providers={providers}
            model={current}
            effort={level || ""}
            close={() => show(false)}
            selectModel={(p, m, e) => pick.change(modelChoice(m, e), p)}
          />
        </Suspense>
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
