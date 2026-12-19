import { useRef, useState } from "react";
import { reason, rpc, type Data } from "./api";
import { notice } from "./message_base";

type Response = { decision: "allow" | "always" | "deny" } | { decision: "reply"; answers: Data };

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
      const home = await rpc("home").catch(() => null);
      if (home && !home.pending.some(({ item }) => item.id === id && String(item.thread_id) === thread)) {
        notice.background("fail", "That question is no longer open. It expired or was already answered.");
        refresh();
        return;
      }
      const message = reason(e);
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
