// Pure helpers of the stress harness (scripts/stress.mjs): statistics, the tables docs/STRESS.md is made of, the stored-message
// generator for long chats, and the budgets a run is judged against. No I/O here, so scripts/stress.test.mjs can prove them.

export const median = (xs) => {
  if (!xs.length) return NaN;
  const s = [...xs].sort((a, b) => a - b), m = s.length >> 1;
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};
/** Nearest-rank percentile (p in 0..100) of a non-empty list. */
export const percentile = (xs, p) => {
  if (!xs.length) return NaN;
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.max(0, Math.ceil((p / 100) * s.length) - 1))];
};
export const round = (n, d = 1) => (Number.isFinite(n) ? Math.round(n * 10 ** d) / 10 ** d : n);
export const mb = (bytes) => round(bytes / 1048576, 1);

/** A markdown table: `cols` are header strings, `rows` arrays of cells. Cells never carry a pipe or a newline. */
export function table(cols, rows) {
  const cell = (c) => String(c ?? "").replace(/\|/g, "/").replace(/\r?\n/g, " ");
  return [`| ${cols.map(cell).join(" | ")} |`, `|${cols.map(() => "---").join("|")}|`, ...rows.map((r) => `| ${r.map(cell).join(" | ")} |`)].join("\n");
}

/**
 * Stored thread messages shaped like the store's `thread_messages` rows: `turns` turns of one user message and `perTurn` agent
 * events each (text, steps, a closing text, an exit), oldest first, ids ascending. `rows` is therefore turns * (1 + perTurn).
 */
export function storedChat(threadId, turns, perTurn = 6) {
  const out = []; let id = 0, at = 1_700_000_000_000;
  const row = (role, kind, body) => out.push({ id: ++id, thread_id: threadId, role, kind, body: typeof body === "string" ? body : JSON.stringify(body), created_at: (at += 1500) });
  for (let t = 0; t < turns; t++) {
    row("user", "text", `Turn ${t}: change the settings page and run the tests.`);
    row("agent", "event", { type: "text", delta: `Turn ${t}: reading the settings page first.` });
    for (let s = 0; s < Math.max(0, perTurn - 3); s++) row("agent", "event", { type: "step", kind: s % 2 ? "term" : "edit", label: s % 2 ? "Ran" : "Wrote", target: s % 2 ? "npm test" : `src/settings/panel-${t}-${s}.tsx`, status: "done", added: 4, removed: 1, id: `s${t}-${s}` });
    row("agent", "event", { type: "text", delta: `Turn ${t}: done, tests pass.` });
    row("agent", "event", { type: "exit", code: 0, duration_ms: 4000, stderr_tail: "" });
  }
  return out;
}

/** Budgets (owner, wave 7: speed, memory, what the UI shows). A measured value over its budget is a finding, not a pass. */
export const BUDGET = {
  gitInfoMs: 500,          // project_info on a big repo: for-each-ref + symbolic-ref
  statusMs: 2000,          // git status --porcelain before a branch switch
  openChatMs: 1000,        // click on a stored chat to its last message on screen
  longTaskMs: 200,         // no single main-thread task over this while opening or streaming
  heapMb: 300,             // JS heap after opening the biggest chat
  kidsDoneMs: 5000,        // ten sub-agents streaming to done
};

/** `ok` when `value` is within `limit`; the text a table cell shows. */
export const verdict = (value, limit) => (value <= limit ? "within" : "over");
