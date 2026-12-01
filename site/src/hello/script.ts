import type { PilotKey } from '@/brand/pilots';
import { TOOLS, type ToolKey } from '@/landing/works-with';

/**
 * What Nova asks on the hello page, and how it reads an answer. A visitor can type anything: each
 * reader looks for the words it knows and says so when it finds none, so Nova asks again instead of
 * guessing. Nothing here talks to a model or leaves the page.
 */
export type StepKey = 'plans' | 'team' | 'jobs' | 'brain' | 'rules' | 'run' | 'done';

export const JOBS = [
  { key: 'code', label: 'Code', pilot: 'shipper', words: ['code', 'coding', 'build', 'ship', 'bug', 'dev', 'engineer', 'deploy', 'pull request', 'app', 'product', 'software'] },
  { key: 'research', label: 'Research', pilot: 'scout', words: ['research', 'reading', 'find', 'sources', 'market', 'competitor'] },
  { key: 'inbox', label: 'Inbox', pilot: 'messenger', words: ['inbox', 'mail', 'repl', 'reminder', 'messages', 'support'] },
  { key: 'design', label: 'Design', pilot: 'maker', words: ['design', 'screens', 'image', 'figma', 'assets', 'brand'] },
  { key: 'writing', label: 'Writing', pilot: 'writer', words: ['writ', 'docs', 'posts', 'blog', 'copy', 'content', 'marketing'] },
  { key: 'planning', label: 'Planning', pilot: 'planner', words: ['plan', 'schedul', 'calendar', 'follow up', 'roadmap', 'meetings'] },
  { key: 'overnight', label: 'Overnight jobs', pilot: 'night-shift', words: ['overnight', 'night', 'long job', 'sleep'] },
] as const satisfies readonly { key: string; label: string; pilot: PilotKey; words: readonly string[] }[];
export type JobKey = (typeof JOBS)[number]['key'];

export const SOURCES = [
  { key: 'slack', name: 'Slack', logo: '/logos/slack.svg', words: ['slack'], docs: 412 },
  { key: 'gmail', name: 'Gmail', logo: '/logos/gmail.svg', words: ['gmail', 'mail', 'inbox'], docs: 1280 },
  { key: 'notion', name: 'Notion', logo: '/logos/notion.svg', words: ['notion', 'wiki', 'handbook'], docs: 96 },
  { key: 'granola', name: 'Granola', logo: '/logos/granola.svg', words: ['granola', 'meeting', 'calls', 'transcript', 'zoom'], docs: 58 },
  { key: 'drive', name: 'Google Drive', logo: '/logos/google.svg', words: ['drive', 'google', 'docs', 'sheets'], docs: 233 },
  { key: 'github', name: 'GitHub', logo: '/logos/github.svg', words: ['github', 'repo', 'code', 'pull request'], docs: 174 },
  { key: 'linear', name: 'Linear', logo: '/logos/linear.svg', words: ['linear', 'issues', 'tickets'], docs: 141 },
  { key: 'claude', name: 'Claude chats', logo: '/logos/claude-code.svg', words: ['claude', 'chats', 'chat history', 'conversations'], docs: 87 },
] as const;
export type SourceKey = (typeof SOURCES)[number]['key'];

/** Places a brain can also be read from, named in an answer but not offered as a tile. */
const OTHER_MEMORY = ['supermemory', 'mem0', 'obsidian', 'folder', 'files', 'markdown', 'another ai', 'chatgpt memory', 'memory tool'];

export const MODES = [
  { key: 'full', label: 'Full access', icon: 'zap', line: 'Pilots run everything and tell you after.', words: ['full', 'everything', 'skip', 'all of it', 'no asking', 'never ask'] },
  { key: 'auto', label: 'Auto', icon: 'shield-check', line: 'Safe steps go through. Nova stops at the ones that matter.', words: ['auto', 'sensible', 'judg', 'safe', 'you decide', 'default', 'middle'] },
  { key: 'edits', label: 'Accept edits', icon: 'pencil', line: 'Edits go through. Commands wait for you.', words: ['edit', 'careful', 'ask', 'commands wait', 'strict', 'always'] },
] as const;
export type ModeKey = (typeof MODES)[number]['key'];

export interface Setup {
  plans: ToolKey[];
  /** True when the visitor also named a tool Nova does not list. */
  ownTool: boolean;
  /** True once the plans question is answered, even with "none". */
  plansAsked: boolean;
  team: 'solo' | 'team' | null;
  size: number;
  jobs: JobKey[];
  sources: SourceKey[];
  /** A memory tool the visitor named that comes in through its connector. */
  otherMemory: string | null;
  brainAsked: boolean;
  mode: ModeKey | null;
  /** The answer to the one approval: null while it waits or was never asked. */
  approved: boolean | null;
}
export const EMPTY: Setup = { plans: [], ownTool: false, plansAsked: false, team: null, size: 1, jobs: [], sources: [], otherMemory: null, brainAsked: false, mode: null, approved: null };

const PLAN_WORDS: Record<ToolKey, string[]> = {
  'claude-code': ['claude', 'anthropic', 'opus', 'sonnet'],
  codex: ['codex', 'chatgpt', 'openai', 'gpt'],
  antigravity: ['antigravity', 'gemini', 'google'],
  grok: ['grok', 'xai', 'x.ai', 'supergrok'],
  cursor: ['cursor'],
  opencode: ['opencode', 'open code'],
  devin: ['devin', 'cognition', 'windsurf'],
};

const lower = (s: string) => ` ${s.toLowerCase().replace(/[^a-z0-9.+ ]+/g, ' ')} `;
const has = (text: string, words: readonly string[]) => words.some((w) => text.includes(w));
const NO = [' no ', ' none ', ' nothing ', ' nope ', ' not yet ', ' nowhere ', " don't ", ' dont '];

/** The plans named in an answer; an empty list for "none"; null when it names nothing Nova knows. */
export function readPlans(answer: string): ToolKey[] | null {
  const t = lower(answer);
  const found = TOOLS.map((x) => x.key).filter((k) => has(t, PLAN_WORDS[k]));
  if (found.length) return found;
  if (has(t, [' all ', ' every '])) return TOOLS.map((x) => x.key);
  return has(t, NO) ? [] : null;
}

/** A tool that is not on the list: a custom one, a local one, the one that comes out next. */
export function readOwnTool(answer: string): boolean {
  return has(lower(answer), [' custom', ' my own', ' own tool', ' another', ' other ', ' something else', ' ollama', ' local model', ' next one']);
}

/** One person or a team, and how many when a number is given. */
export function readTeam(answer: string): { team: 'solo' | 'team'; size: number } | null {
  const t = lower(answer);
  const n = Number(t.match(/\b(\d{1,4})\b/)?.[1] ?? NaN);
  if (n > 1) return { team: 'team', size: n };
  if (has(t, [' team', ' we ', ' us ', ' company', ' people', ' cofounder', ' co founder', ' startup', ' agency', ' few of ', ' both', ' employees', ' org'])) return { team: 'team', size: 4 };
  if (n === 1 || has(t, [' solo', ' just me', ' me ', ' myself', ' alone', ' one ', ' only me', ' i ', ' founder', ' freelanc', ' indie'])) return { team: 'solo', size: 1 };
  return null;
}

export function readJobs(answer: string): JobKey[] | null {
  const t = lower(answer);
  const found = JOBS.filter((j) => has(t, j.words)).map((j) => j.key);
  if (found.length) return found;
  return has(t, [' everything', ' all of ', ' all ']) ? ['code', 'research', 'inbox'] : null;
}

export function readSources(answer: string): { sources: SourceKey[]; other: string | null } | null {
  const t = lower(answer);
  const sources = SOURCES.filter((s) => has(t, s.words)).map((s) => s.key);
  const other = OTHER_MEMORY.find((w) => t.includes(w)) ?? null;
  if (sources.length || other) return { sources, other };
  if (has(t, [...NO, ' head', ' brain ', ' memory ', ' everywhere', ' all over'])) return { sources: [], other: null };
  return null;
}

export function readMode(answer: string): ModeKey | null {
  const t = lower(answer);
  return MODES.find((m) => has(t, m.words))?.key ?? null;
}

/** Yes or no to the one approval. */
export function readDecision(answer: string): boolean | null {
  const t = lower(answer);
  if (has(t, [' decline', ' no ', ' stop', ' don', ' wait', ' hold', ' cancel', ' nope'])) return false;
  if (has(t, [' approve', ' ok', ' yes', ' go', ' ship', ' do it', ' sure', ' fine', ' yep', ' y '])) return true;
  return null;
}

/** "A", "A and B", "A, B and C". */
export function list(names: readonly string[]): string {
  if (names.length <= 1) return names[0] ?? '';
  return `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

export const planName = (k: ToolKey) => TOOLS.find((t) => t.key === k)!.name;
export const job = (k: JobKey) => JOBS.find((j) => j.key === k)!;
export const source = (k: SourceKey) => SOURCES.find((s) => s.key === k)!;
export const mode = (k: ModeKey) => MODES.find((m) => m.key === k)!;

/** The answer Nova offers for a step: what one press of Enter sends. */
export const OFFERS: Record<StepKey, string> = {
  plans: 'Claude Code and Codex',
  team: 'Just me',
  jobs: 'Code and my inbox',
  brain: 'Slack, Notion and my Claude chats',
  rules: 'Auto',
  run: 'Approve',
  done: 'How do I get Nova?',
};

/** After the setup: the few things Nova can answer on this page. Anything else, it says so. */
export function readAfter(answer: string): 'get' | 'pilot' | 'private' | 'again' | 'team' | null {
  const t = lower(answer);
  if (has(t, [' again', ' start over', ' restart', ' reset', ' redo'])) return 'again';
  if (has(t, [' get ', ' install', ' download', ' try ', ' sign up', ' start ', ' when ', ' available', ' mac', ' windows', ' linux'])) return 'get';
  if (has(t, [' pilot', ' agent', ' bot'])) return 'pilot';
  if (has(t, [' privat', ' data', ' safe', ' secur', ' local', ' cloud', ' token', ' key'])) return 'private';
  if (has(t, [' team', ' friend', ' invite', ' share', ' join'])) return 'team';
  return null;
}
