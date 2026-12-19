import { useSyncExternalStore } from "react";
import { queries, reason, rpc, type Data } from "./api";
import { notice } from "./message_base";

type Response = { decision: "allow" | "always" | "deny" } | { decision: "reply"; answers: Data };

export function preventRepeat(e: React.KeyboardEvent) {
  if (e.key === "Enter" && e.repeat) e.preventDefault();
}

export function useAnswer(thread: string, id: string, refresh: () => void) {
  const question = queries.answer(thread, id);
  const state = useSyncExternalStore(question.subscribe, question.getSnapshot, question.getSnapshot);
  const answer = async (response: Response) => {
    const attempt = question.begin();
    if (!attempt) return;
    try {
      await rpc("answer", { thread, id, ...response });
    } catch (e) {
      if (!attempt.current()) return;
      // "Question expired or incomplete" covers both. Only the owning thread can still answer.
      const message = reason(e);
      const ended = message === "That question is no longer open: its run ended.";
      const expired = ended || message === "Question expired";
      const home = expired ? null : await rpc("home").catch(() => null);
      if (!attempt.current()) return;
      if (expired || (home && !home.pending.some(({ item }) => item.id === id && String(item.thread_id) === thread))) {
        notice.background("fail", ended ? message : "Question no longer open. It expired or was answered.");
        refresh();
        return;
      }
      attempt.reject(home && response.decision === "reply" && message === "Question expired or incomplete"
        ? "Check your answers and try again." : message);
      return;
    }
    // Keep the decision locked until the refreshed list removes it.
    if (attempt.current()) refresh();
  };
  return { answer, busy: state?.busy ?? false, error: state?.error ?? "" };
}
