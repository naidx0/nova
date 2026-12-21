// What a thread row says in the desktop sidebar and on the phone page (desktop/go).
export type RowState = "NeedsYou" | "Working" | "Waiting" | "Failed" | "Stopped" | "Done" | "Idle";
// A thread row's corner state, derived on every draw and never stored: Needs you, then Working or Waiting from the
// live run, then Failed, Stopped or Done while the thread last changed after the person last saw it (the open thread
// is seen), else Idle, which shows only how long ago it last moved. Opened Done threads are not settled for the person.
export function rowState(t: { status: string; last_at_ms?: number }, needs: boolean, seenAt = 0, open = false): RowState {
  if (needs) return "NeedsYou";
  if (t.status === "Working" || t.status === "Waiting") return t.status;
  const unseen = !open && (t.last_at_ms ?? 0) > seenAt;
  return unseen && (t.status === "Failed" || t.status === "Stopped" || t.status === "Done") ? t.status : "Idle";
}
// How long ago a thread last moved, in one unit: now, 9m, 2h, 1d.
export function ago(at?: number, now = Date.now()) {
  const s = Math.max(0, (now - (at || now)) / 1000);
  return s < 60 ? "now" : s < 3600 ? Math.floor(s / 60) + "m" : s < 86400 ? Math.floor(s / 3600) + "h" : Math.floor(s / 86400) + "d";
}
