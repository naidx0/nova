// The Pull request tool: a thread's request with its checks, reviews and merge, and the watch that fixes it
// (docs/CORE-API.md, "The PR panel"). Its own chunk: nothing here loads until the tool opens.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  rpc,
  reason,
  type MergeMethod,
  type Mergeability,
  type PrCheck,
  type PrDetail,
  type PrPanelData,
  type PrStatus,
  type PrWatch,
} from "./api";
import { AlertCircle, Check, CheckCircle, ChevronRight, Avatar, ExternalLink, GitPullRequest, RefreshCw, Ring, Shimmer, Warning, X } from "./icons";
import { SelectPill } from "./select_pill";
import "./pr_panel.css";

export const POLL_MIN = 15_000;
export const POLL_MAX = 120_000;

/** The wait in ms before the panel reads its request again: none once it is merged, closed or gone, the shortest
 * after a read that changed what the panel shows, else twice the last wait, up to POLL_MAX. */
export function nextPoll(last: number, changed: boolean, state: string): number | null {
  if (state === "merged" || state === "closed" || state === "none") return null;
  return changed ? POLL_MIN : Math.min(POLL_MAX, Math.max(POLL_MIN, last * 2));
}

/** What a read shows, as one string: a read with the same print as the last changed nothing. */
export function print(d: PrPanelData) {
  const s = d.status as Partial<PrStatus> & { state: string };
  const detail = d.detail && "threads" in d.detail ? d.detail : undefined;
  return JSON.stringify([
    s.state, s.head_sha, s.mergeability, s.review, s.check_rows?.map((c) => c.state),
    detail?.threads.map((t) => t.comments.length), detail?.reviews.length, detail?.queued, d.watch.watching, d.watch.log.at(-1),
  ]);
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const short = (sha: string) => sha.slice(0, 7);
const methodNames: Record<MergeMethod, string> = { merge: "Merge commit", squash: "Squash and merge", rebase: "Rebase and merge" };
const methodSays: Record<MergeMethod, string> = { merge: "with a merge commit", squash: "as one squashed commit", rebase: "rebased onto it" };
const reviewWords: Record<string, string> = {
  APPROVED: "Approved",
  CHANGES_REQUESTED: "Changes requested",
  REVIEW_REQUIRED: "Review required",
};

/** The word the panel leads with for whether the request can merge, and its tone. */
export function stateWord(s: PrStatus): [string, "ok" | "bad" | "wait" | "done"] {
  const words: Record<Mergeability, [string, "ok" | "bad" | "wait" | "done"]> = {
    ready: ["Ready to merge", "ok"],
    conflicts: ["Conflicts", "bad"],
    checks_failing: ["Checks failing", "bad"],
    waiting: [s.checks[2] ? "Waiting on checks" : "Waiting on GitHub", "wait"],
    blocked: ["Blocked", "wait"],
    draft: ["Draft", "wait"],
    merged: ["Merged", "done"],
    closed: ["Closed", "wait"],
  };
  return words[s.mergeability];
}

/** The line under the word: why, in the request's own terms. */
export function stateNote(s: PrStatus) {
  switch (s.mergeability) {
    case "ready":
      return s.checks[0] ? "" : "No checks ran";
    case "conflicts":
      return `${s.head} conflicts with ${s.base}`;
    case "checks_failing":
      return `${plural(s.checks[1], "check")} failed`;
    case "waiting":
      return s.checks[2] ? `${plural(s.checks[2], "check")} still running` : "Working out whether it can merge";
    case "blocked":
      return reviewWords[s.review] ?? (s.merge_state === "BEHIND" ? `Behind ${s.base}` : "Branch protection holds it");
    case "draft":
      return "A draft cannot merge";
    case "merged":
      return `Merged into ${s.base}`;
    case "closed":
      return "Closed without merging";
  }
}

const checkOrder = { fail: 0, pending: 1, pass: 2 };
const checkIcon = { fail: X, pending: Ring, pass: Check };
const isJob = (url: string) => /\/actions\/runs\/\d+\/job\/\d+/.test(url);
const open = (url: string) => void window.nova.openExternal(url);

function Log({ text }: { text: string }) {
  return <pre className="prLog" ref={(el) => { if (el) el.scrollTop = el.scrollHeight; }}>
    {text.split(/(?<=\n)/).map((line, i) => {
      const kind = /^\s*- Expected/.test(line) ? "prDel" : /^\s*\+ Received/.test(line) ? "prAdd" : "";
      return kind ? <span key={i} className={kind}>{line}</span> : line;
    })}
  </pre>;
}

function Checks({ status, thread }: { status: PrStatus; thread: number }) {
  const [logs, setLogs] = useState<Record<string, string | { error: string } | null>>({});
  const rows = [...status.check_rows].sort((a, b) => checkOrder[a.state] - checkOrder[b.state]);
  const passed = status.checks[0] - status.checks[1] - status.checks[2];
  async function toggle(c: PrCheck) {
    if (c.url in logs) return setLogs(({ [c.url]: _, ...rest }) => rest);
    setLogs((l) => ({ ...l, [c.url]: null }));
    const log = await rpc("pr_check_log", { thread_id: thread, url: c.url }).then((r) => r.log, (e) => ({ error: reason(e) }));
    setLogs((l) => (c.url in l ? { ...l, [c.url]: log } : l));
  }
  return (
    <section className="prSection" aria-label="Checks">
      <h4>
        <span>Checks</span>
        <span className="prCount">{rows.length ? `${passed} of ${rows.length} passed` : "None"}</span>
      </h4>
      {rows.map((c) => {
        const Icon = checkIcon[c.state];
        const log = logs[c.url];
        return (
          <div key={c.url || c.name} className="prCheck" data-state={c.state}>
            <div className="prRow">
              <span className="prGlyph"><Icon /></span>
              <span className="prName">{c.name}</span>
              {c.state === "fail" && isJob(c.url) && (
                <button type="button" className="prLink" aria-expanded={c.url in logs} onClick={() => void toggle(c)}>
                  <ChevronRight className="caret" />
                  Log
                </button>
              )}
              {c.url && (
                <button type="button" className="prIcon" title={`Open ${c.name} on GitHub`} onClick={() => open(c.url)}>
                  <ExternalLink />
                </button>
              )}
            </div>
            {c.url in logs && (
              log === null ? <p className="prQuiet">Reading the log...</p>
              : typeof log === "object" ? <p className="prQuiet">{log.error}</p>
              : <Log text={log} />
            )}
          </div>
        );
      })}
    </section>
  );
}

function Reviews({ status, detail }: { status: PrStatus; detail: PrDetail | { error: string } | null }) {
  const read = detail && "threads" in detail ? detail : undefined;
  const words = read?.reviews.filter((r) => r.state === "CHANGES_REQUESTED") ?? [];
  return (
    <section className="prSection" aria-label="Review">
      <h4>
        <span>Review</span>
        <span className="prCount">{reviewWords[status.review] ?? "No decision yet"}</span>
      </h4>
      {detail && "error" in detail && <p className="prQuiet">{detail.error}</p>}
      {read && (
        <div className="prRow">
          <span className="prGlyph">{read.threads.length ? <AlertCircle /> : <CheckCircle />}</span>
          <span className="prName">
            {read.threads.length ? plural(read.threads.length, "unresolved comment") : "No unresolved comments"}
          </span>
        </div>
      )}
      {read?.threads.map((t) => {
        const first = t.comments[0];
        return (
          <button type="button" key={first?.id ?? t.path} className="prComment" disabled={!first?.url}
            onClick={() => first?.url && open(first.url)}>
            <span className="prWhere">
              {t.path}{t.line != null && `:${t.line}`}
              {t.outdated && <span className="prTag">Outdated</span>}
            </span>
            {first && <span className="prSaid"><b>{first.author}</b> {first.body}</span>}
            {t.comments.length > 1 && <span className="prQuiet">{plural(t.comments.length - 1, "reply")}</span>}
          </button>
        );
      })}
      {words.map((r) => (
        <button type="button" key={r.id} className="prComment" disabled={!r.url} onClick={() => r.url && open(r.url)}>
          <span className="prWhere prKind">Changes requested</span>
          <span className="prSaid"><b>{r.author}</b> {r.body}</span>
        </button>
      ))}
    </section>
  );
}

function Merge({ status, detail, settings, busy, submit, clearError }: {
  status: PrStatus;
  detail?: PrDetail;
  settings?: PrDetail;
  busy: boolean;
  submit: (method: MergeMethod, drop: boolean) => void;
  clearError: () => void;
}) {
  const methods = settings?.methods.length ? settings.methods : (["merge"] as MergeMethod[]);
  const [method, pick] = useState<MergeMethod>(settings?.default_method ?? methods[0]);
  const [question, ask] = useState<{ initial: boolean; drop: boolean }>();
  const ready = status.mergeability === "ready";
  // A failed read says nothing about a change to the default the person saw.
  if (question && (!ready || (detail && detail.delete_branch !== question.initial))) ask(undefined);
  useEffect(() => {
    if (settings) pick((m) => (settings.methods.includes(m) ? m : settings.default_method));
  }, [settings?.methods.join()]);
  return (
    <section className="prSection" aria-label="Merge">
      <h4><span>Merge</span></h4>
      <div className="prMergeOptions">
        {methods.length > 1 ? (
          <SelectPill inline label="Merge method" value={method} disabled={busy || !ready}
            options={methods.map((m) => ({ value: m, label: methodNames[m] }))} onChange={(v) => pick(v as MergeMethod)} />
        ) : (
          <span className="prQuiet">{methodNames[method]}</span>
        )}
      </div>
      {busy ? (
        <div className="prButtons">
          <button type="button" className="sq solid" disabled>Merging...</button>
        </div>
      ) : question ? (
        <div className="prConfirm" role="group" aria-label="Confirm merge">
          <p>
            Merge #{status.number} into <span className="mono">{status.base}</span> {methodSays[method]}, at{" "}
            <span className="mono">{short(status.head_sha)}</span>?
          </p>
          <label className="prSwitch">
            <button type="button" role="switch" aria-checked={question.drop} aria-label="Delete the branch on GitHub"
              onClick={() => ask({ ...question, drop: !question.drop })}>
              <i />
            </button>
            Delete branch
          </label>
          <div className="prButtons">
            <button type="button" className="sq solid" disabled={!ready || !settings} onClick={() => {
              ask(undefined);
              submit(method, question.drop);
            }}>
              Merge
            </button>
            <button type="button" className="sq" onClick={() => ask(undefined)}>Cancel</button>
          </div>
        </div>
      ) : (
        <div className="prButtons">
          <button type="button" className="sq solid" disabled={!ready}
            title={ready ? undefined : `${stateWord(status)[0]}: ${stateNote(status)}`} onClick={() => {
              const initial = detail?.delete_branch ?? false;
              clearError();
              ask({ initial, drop: initial });
            }}>
            <GitPullRequest />
            Merge pull request
          </button>
        </div>
      )}
    </section>
  );
}

function Watch({ watch, thread, done, fork }: { fork?: boolean; watch: PrWatch; thread: number; done: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  async function flip() {
    setBusy(true);
    setError(undefined);
    await rpc("thread_pr_watch", { thread_id: thread, on: !watch.watching }).catch((e) => setError(reason(e)));
    setBusy(false);
    done();
  }
  const when = (at: number) => new Date(at).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return (
    <section className="prSection" aria-label="Auto-fix">
      <label className="prSwitch prWatch">
        <span>
          <b>Watch this PR and fix</b>
          <span className="prQuiet">
            {fork ? "Auto-fix is unavailable for forks." :
              `Sends the agent a failing check's log or a new review comment, up to ${watch.limit} times a push. It never merges or force-pushes.`}
          </span>
        </span>
        <button type="button" role="switch" aria-checked={watch.watching} aria-label="Watch this PR and fix"
          disabled={busy || (fork && !watch.watching)} onClick={() => void flip()}>
          <i />
        </button>
      </label>
      {error && <p className="prError" role="alert">{error}</p>}
      {watch.watching && (
        <div className="prWatching">
          <div className="prRow">
            <Ring />
            <span className="prName"><Shimmer text="Watching PR" /></span>
            {watch.head && <span className="prQuiet">{watch.tries} of {watch.limit} on <span className="mono">{short(watch.head)}</span></span>}
          </div>
          {[...watch.log].reverse().map((d) => (
            <div key={d.at + d.text} className="prDid">
              <span className="prQuiet">{when(d.at)}</span>
              <span>{d.text}</span>
            </div>
          ))}
        </div>
      )}
    </section>
  );
}

/** A command requests a read. Only a later successful read for its exact target can enable Merge again. */
export function PrView({ data, thread, refresh }: {
  data?: PrPanelData;
  thread: number;
  refresh: () => void;
}) {
  const status = data?.status;
  const detail = data?.detail && "threads" in data.detail ? data.detail : undefined;
  const target = status && "head_sha" in status
    ? JSON.stringify([thread, status.url, status.head_sha, status.base]) : "";
  const [snapshot, remember] = useState<{ target: string; status: PrStatus; detail: PrDetail }>();
  const current = useRef(target);
  const [pending, setPending] = useState<string[]>([]);
  const running = useRef(new Set<string>());
  const [error, setError] = useState<{ target: string; message: string }>();
  useLayoutEffect(() => {
    current.current = target;
    if (!detail || !status || !("head_sha" in status)) return;
    remember({ target, status, detail });
    // A poll that returns while the command is running cannot confirm its outcome.
    if (!running.current.has(target)) {
      setPending(previous => previous.includes(target) ? previous.filter(t => t !== target) : previous);
    }
  }, [data, target]);
  const previous = snapshot?.target === target ? snapshot : undefined;
  const settings = detail ?? previous?.detail;
  const busy = pending.includes(target);
  async function submit(method: MergeMethod, drop: boolean) {
    if (!status || !("head_sha" in status) || busy) return;
    running.current.add(target);
    setPending(previous => [...previous, target]);
    try {
      await rpc("pr_merge", {
        thread_id: thread, url: status.url, head: status.head_sha, base: status.base, method, delete_branch: drop,
      });
    } catch (e) {
      if (current.current === target) setError({ target, message: reason(e) });
    } finally {
      running.current.delete(target);
      refresh();
    }
  }
  if (!data) return <div className="prEmpty"><Ring /><b>Reading the pull request...</b></div>;
  const s = data.status;
  if (s.state === "none")
    return (
      <div className="prEmpty">
        <GitPullRequest />
        <b>No pull request yet</b>
        <p>When this thread's agent opens one, it shows here with its checks, reviews and a Merge button.</p>
      </div>
    );
  if (s.state === "unknown")
    return (
      <>
        <div className="prEmpty">
          <Warning />
          <b>GitHub could not be read</b>
          <p>{s.why.startsWith("gh is not signed in") ? "GitHub CLI isn't signed in" : s.why.replace(/\.+$/, "")}. Nothing merges and the watch sends nothing until it can.</p>
          <button type="button" className="sq" onClick={() => refresh()}>
            <RefreshCw />
            Try again
          </button>
        </div>
        {data.watch.watching && <Watch watch={data.watch} thread={thread} done={refresh} />}
      </>
    );
  // An incomplete read may revoke readiness but cannot grant it.
  const decision = !detail && s.mergeability === "ready" && previous ? previous.status : s;
  const [word, tone] = stateWord(decision);
  const live = s.state === "open" || s.state === "draft";
  const queued = live && !busy && settings?.queued;
  const refused = live && !queued && error?.target === target && error.message;
  const merging = live && busy;
  const message = refused || (merging ? "Checking the merge status."
    : queued ? "Waiting for GitHub to merge this request."
    : decision.mergeability === "conflicts" ? <><span className="mono">{s.head}</span> conflicts with <span className="mono">{s.base}</span></>
    : s.mergeability === "merged" ? <>Merged into <span className="mono">{s.base}</span></>
    : stateNote(decision));
  return (
    <>
      <div className="prHead">
        <button type="button" className="prTitle" title="Open on GitHub" onClick={() => open(s.url)}>
          <b>{s.title}</b>
          <span className="prQuiet">#{s.number}</span>
        </button>
        <div className="prMeta">
          <span className="mono truncate" title={s.head}>{s.head}</span>
          <span className="prBase">
            <ChevronRight />
            <span className="mono truncate" title={s.base}>{s.base}</span>
            {s.additions != null && (
              <span className="stats">
                <span className="green">+{s.additions}</span> <span className="red">−{s.deletions ?? 0}</span>
              </span>
            )}
          </span>
        </div>
      </div>
      <div className="prState" data-tone={refused ? "bad" : merging || queued ? "wait" : tone}>
        <b>{refused ? "Merge refused" : merging ? "Waiting on GitHub" : queued ? "Queued" : word}</b>
        {message && <span role={refused ? "alert" : undefined}>{message}</span>}
      </div>
      {live && !queued && <Merge key={target} status={decision} detail={detail} settings={settings} busy={busy}
        submit={submit} clearError={() => setError(undefined)} />}
      <Checks key={s.head_sha} status={s} thread={thread} />
      <Reviews status={s} detail={data.detail} />
      {!!detail?.participants.length && (
        <section className="prSection" aria-label="Participants">
          <h4><span>Participants</span><span className="prCount">{detail.participants.length}</span></h4>
          <div className="prPeople">
            {detail.participants.map((p) => <span key={p}><Avatar profile={{ name: p }} />{p}</span>)}
          </div>
        </section>
      )}
      {live && <Watch fork={s.cross_repo} watch={data.watch} thread={thread} done={refresh} />}
    </>
  );
}

/** The Pull request tool for thread `thread`: reads on open, then on a backoff (nextPoll) while the window and the
 * panel are shown, at once when the watch or the worktree says something changed, and never once it landed. */
export function PrPanel({ thread, hidden }: { thread?: string; hidden: boolean }) {
  return <ThreadPanel key={thread} thread={thread} hidden={hidden} />;
}

function ThreadPanel({ thread, hidden }: { thread?: string; hidden: boolean }) {
  const id = Number(thread);
  const generation = useRef(0);
  const [data, setData] = useState<PrPanelData>();
  const active = useRef(false);
  const wait = useRef(POLL_MIN);
  const last = useRef("");
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const reading = useRef<"no" | "yes" | "again">("no");
  const away = () => hidden || document.hidden;
  const read = useCallback(async () => {
    clearTimeout(timer.current);
    if (!Number.isFinite(id) || away()) return;
    const started = generation.current;
    if (reading.current !== "no") return void (reading.current = "again");
    reading.current = "yes";
    const got = await rpc("thread_pr_panel", { thread_id: id }).catch((e): PrPanelData => ({
      status: { state: "unknown", why: reason(e) },
      detail: null,
      watch: { watching: false, verdict: null, fixes: 0, head: "", tries: 0, limit: 3, log: [] },
    }));
    if (started !== generation.current || away()) return;
    // Set by a read asked for while this one was out.
    const again = (reading.current as string) === "again";
    reading.current = "no";
    const now = print(got);
    const next = nextPoll(wait.current, now !== last.current, got.status.state);
    last.current = now;
    setData({ ...got });
    if (again) return void read();
    if (next == null || away()) return;
    wait.current = next;
    timer.current = setTimeout(() => void read(), next);
  }, [id, hidden]);
  useEffect(() => {
    active.current = !hidden;
    const cancel = () => {
      generation.current++;
      reading.current = "no";
      clearTimeout(timer.current);
    };
    if (!hidden) {
      wait.current = POLL_MIN;
      void read();
    }
    const shown = () => {
      if (document.hidden) cancel();
      else if (!hidden) void read();
    };
    document.addEventListener("visibilitychange", shown);
    const off = window.nova.listen(({ topic, payload }) => {
      if ((topic === "thread://pr_watch" || topic === "thread://worktree") && String(payload?.thread_id) === thread && !away())
        void read();
    });
    return () => {
      active.current = false;
      cancel();
      document.removeEventListener("visibilitychange", shown);
      off();
    };
  }, [read]);
  if (!Number.isFinite(id)) return <p className="prQuiet prEmpty">Open a thread to see its pull request.</p>;
  return (
    <div className="scroll prPanel">
      <PrView data={data} thread={id} refresh={() => {
        if (!active.current) return;
        // Retire any poll started before the command finished.
        generation.current++;
        reading.current = "no";
        wait.current = POLL_MIN;
        void read();
      }} />
    </div>
  );
}
export default PrPanel;
