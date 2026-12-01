/**
 * The company of twelve, straight from the brand book's pilots.json: each Pilot is an
 * open-bot-avatar definition (one outline, two pill eyes) with the colour it ships with.
 * Nothing here redraws a Pilot; the engine renders every one.
 */
import type { AvatarDefinition } from 'open-bot-avatar';
import BOOK from '../../../docs/brand/concepts/good-company/pilots.json';
import TOKENS from '../../../docs/brand/concepts/good-company/tokens.json';

export interface PilotSpec {
  key: string;
  name: string;
  job: string;
  does: string;
  hex: string;
  /** "ink": a paper-coloured Pilot that sits on an ink tile when the ground is light. */
  ground: string;
  definition: AvatarDefinition;
}

export const PILOTS: PilotSpec[] = BOOK.pilots.map((p) => ({
  key: p.name.toLowerCase().replace(/\s+/g, '-'),
  name: p.name,
  job: p.job,
  does: p.does,
  hex: p.hex,
  ground: p.ground,
  definition: p.definition as AvatarDefinition,
}));

export type PilotKey = 'nova' | 'lead' | 'scout' | 'planner' | 'maker' | 'writer' | 'shipper' | 'reviewer' | 'guard' | 'auditor' | 'messenger' | 'night-shift';

const BY_KEY = new Map(PILOTS.map((p) => [p.key, p]));
export function pilot(key: PilotKey): PilotSpec {
  const p = BY_KEY.get(key);
  if (!p) throw new Error(`no Pilot named ${key} in pilots.json`);
  return p;
}

/** The eight colours a Pilot ships in. A workspace can add its own; the site shows these. */
export const WEAR: { name: string; hex: string }[] = Object.entries(TOKENS.colour.pilotDefaults).map(([name, hex]) => ({ name, hex }));

export const INK = TOKENS.colour.core.ink;
export const PAPER = TOKENS.colour.core.paper;
export const SKY = TOKENS.colour.core.sky;
/** Sky for light grounds: links, focus, and Nova's face where plain sky would not read. */
export const SKY_DEEP = TOKENS.colour.core.skyDeep;
/** What a paper-coloured Pilot is recoloured to on a light ground when it has no ink tile. */
export const GRAPHITE = TOKENS.colour.pilotDefaults.graphite;
/** Ink at 30% over paper: the grey a silhouette is judged in. */
export const SILHOUETTE = '#b9b9b9';

function luminance(hex: string): number {
  const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
}
/** Eyes read against the body: paper eyes on a dark body, ink eyes on everything else. */
export function eyesFor(body: string): string {
  return luminance(body) < 0.12 ? PAPER : INK;
}
