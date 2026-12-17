import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import type { LimitHold } from "../src/limit_card";

const pending: { method: string; params: unknown; reply: (hold: LimitHold | null) => void }[] = [];
window.nova = {
  call: (method: string, params: unknown) => {
    if (method === "thread_limit_targets") return Promise.resolve([]);
    if (method !== "thread_auto_resume") throw Error("Unexpected RPC " + method);
    return new Promise<LimitHold | null>((reply) => pending.push({ method, params, reply }));
  },
} as typeof window.nova;

void import("../src/limit_card").then(({ ThreadActions }) => {
  const root = createRoot(document.getElementById("root")!);
  let refreshes = 0;
  const refresh = () => { refreshes++; };
  const report = (message: string) => { throw Error(message); };
  const limitTest: LimitTest = {
    show(thread: string, hold?: LimitHold) {
      flushSync(() => root.render(<ThreadActions thread={thread} hold={hold} refresh={refresh} report={report} />));
    },
    submitted() {
      return pending.map(({ method, params }) => ({ method, params }));
    },
    acknowledge(hold: LimitHold | null) {
      const request = pending.shift();
      if (!request) throw Error("No pending hold mutation");
      request.reply(hold);
    },
    refreshes: () => refreshes,
  };
  Object.assign(window, { limitTest });
});

export type LimitTest = {
  show: (thread: string, hold?: LimitHold) => void;
  submitted: () => { method: string; params: unknown }[];
  acknowledge: (hold: LimitHold | null) => void;
  refreshes: () => number;
};
