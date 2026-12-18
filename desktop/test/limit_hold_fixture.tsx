import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import type { LimitHold } from "../src/api";

const pending: {
  method: string;
  params: unknown;
  reply: (hold: LimitHold | null) => void;
  fail: (error: Error) => void;
}[] = [];
window.nova = {
  call: (method: string, params: unknown) => {
    if (method === "thread_limit_targets") return Promise.resolve([]);
    if (method !== "thread_auto_resume") throw Error("Unexpected RPC " + method);
    return new Promise<LimitHold | null>((reply, fail) => pending.push({ method, params, reply, fail }));
  },
} as typeof window.nova;

void import("../src/limit_card").then(({ ThreadActions }) => {
  const root = createRoot(document.getElementById("root")!);
  let refreshes = 0;
  const refresh = () => { refreshes++; };
  const messages: string[] = [];
  const report = (message: string) => { messages.push(message); };
  const limitTest: LimitTest = {
    show(thread: string, hold?: LimitHold) {
      flushSync(() => root.render(<ThreadActions thread={thread} hold={hold} refresh={refresh} report={report} />));
      // Lay out here, outside the test's 3 s step budget, so a cold window's first locator does not pay for it.
      void document.body.getBoundingClientRect();
    },
    submitted() {
      return pending.map(({ method, params }) => ({ method, params }));
    },
    acknowledge(hold: LimitHold | null) {
      const request = pending.shift();
      if (!request) throw Error("No pending hold mutation");
      request.reply(hold);
    },
    async reject(message: string) {
      const request = pending.shift();
      if (!request) throw Error("No pending hold mutation");
      request.fail(new Error(message));
      await new Promise((done) => setTimeout(done, 0));
      return messages;
    },
    refreshes: () => refreshes,
  };
  Object.assign(window, { limitTest });
});

export type LimitTest = {
  show: (thread: string, hold?: LimitHold) => void;
  submitted: () => { method: string; params: unknown }[];
  acknowledge: (hold: LimitHold | null) => void;
  reject: (message: string) => Promise<string[]>;
  refreshes: () => number;
};
