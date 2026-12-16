import type { Data } from "./api";

const reportedWindows = (a: Data): Data[] => a.windows || [a.session, a.weekly].filter(Boolean);
// After a reset the engine can send no windows and mark the last reading as lapsed.
export const reportsLimit = (a: Data) => reportedWindows(a).length > 0 || a.state?.why === "lapsed";
export function windowsOf(a: Data): Data[] {
  return reportedWindows(a).filter(
    (w: Data) =>
      Number.isFinite(w.used_pct) && (!w.resets_at || w.resets_at > Date.now()),
  );
}
