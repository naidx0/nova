import { useEffect, useState } from "react";
import { Hash } from "./icons";
import { removedProvider, visibleProviders, type Data, type Pilot, type Provider } from "./api";

export const center = ["Control", "Machines", "Usage", "PRs", "Memory & Audit"];
export const customize = ["Connectors", "Plugins", "Skills", "Routines"];
export const pages = [
  "Activity",
  "Pilots",
  "Artifacts",
  ...center,
  ...customize,
];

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

// A channel's mark: a # on a quiet square, Round 18's 28 px row tile.
export function ChannelTile() {
  return (
    <span className="chTile" aria-hidden>
      <Hash />
    </span>
  );
}
