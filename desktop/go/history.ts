// A long thread on a phone: its newest page is read again on every change, and the pages before it stay as they were.
import type { Data } from "../src/api";

export type Page = { messages: Data[]; earlier?: boolean };

/** The history on screen once the newest page is read again. */
export function joined(kept: Page | undefined, page: Page): Page {
  const first = page.messages[0]?.id;
  // The page is the whole thread, or so much came while this device was away that there is a gap before it.
  if (!kept || !page.earlier || !((kept.messages.at(-1)?.id ?? 0) >= first)) return page;
  const old = kept.messages.filter((m) => m.id < first);
  return { messages: [...old, ...page.messages], earlier: old.length ? kept.earlier : page.earlier };
}

/** The history with the page before `at`, unless it started over while that page was on its way. */
export function extended(kept: Page, older: Page, at: number): Page {
  if (kept.messages[0]?.id !== at) return kept;
  const last = older.messages.at(-1)?.id ?? 0;
  return { messages: [...older.messages, ...kept.messages.filter((m) => m.id > last)], earlier: older.earlier && older.messages.length > 0 };
}
