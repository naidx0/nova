import { useRef, useState } from "react";
import { reason, rpc, type Data } from "./api";
import { notice } from "./message_base";

type Response = { decision: "allow" | "always" | "deny" } | { decision: "reply"; answers: Data };

export function preventRepeat(e: React.KeyboardEvent) {
  if (e.key === "Enter" && e.repeat) e.preventDefault();
}

export function useAnswer(thread: string, id: string, refresh: () => void) {
  const sending = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, fail] = useState("");
  const answer = async (response: Response) => {
    if (sending.current) return;
    sending.current = true;
    setBusy(true);
    fail("");
    try {
      await rpc("answer", { thread, id, ...response });
    } catch (e) {
      // "Question expired or incomplete" covers both. Only the owning thread can still answer.
      const message = reason(e);
      const ended = message === "That question is no longer open: its run ended.";
      const expired = ended || message === "Question expired";
      const home = expired ? null : await rpc("home").catch(() => null);
      if (expired || (home && !home.pending.some(({ item }) => item.id === id && String(item.thread_id) === thread))) {
        notice.background("fail", ended ? message : "Question no longer open. It expired or was answered.");
        refresh();
        return;
      }
      fail(home && response.decision === "reply" && message === "Question expired or incomplete"
        ? "Check your answers and try again." : message);
      sending.current = false;
      setBusy(false);
      if (!home) refresh();
      return;
    }
    // Keep the decision locked until the refreshed list removes it.
    refresh();
  };
  return { answer, busy, error };
}
