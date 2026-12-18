// The Pull request tool: a thread's request with its checks, reviews, merge and the watch that fixes it
// (docs/CORE-API.md, "The PR panel"). Its own chunk: nothing here loads until the tool opens. The engine holds each
// merge (`thread_pr_panel`'s `merge`, `thread://pr_merge`); the panel only draws it and asks for one.
import { useCallback, useEffect, useRef, useState } from "react";
import {
  rpc,
  reason,
  type Mergeability,
  type MergeMethod,
  type PrCheck,
  type PrDetail,
  type PrMerge,
  type PrPanelData,
  type PrStatus,
  type PrWatch,
} from "./api";
import { AlertCircle, Check, CheckCircle, ChevronRight, Avatar, ExternalLink, GitPullRequest, RefreshCw, Ring, Shimmer, Warning, X } from "./icons";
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
    detail?.threads.map((t) => t.comments.length), detail?.reviews.length, d.watch.watching, d.watch.log.at(-1),
    d.merge?.state, d.merge?.can_merge,
  ]);
}

/** `data` with the engine's `merge` for `url` when it is about the head the panel shows (or GitHub cannot be read
 * and it is about the panel's own request): an answer for another head or request changes nothing. */
export function withMerge(data: PrPanelData | undefined, url: string, merge: PrMerge): PrPanelData | undefined {
  // Only the serialized panel reads establish a boot. A late event or reply cannot switch it back.
  if (!data || merge.url !== url || data.merge?.boot_id !== merge.boot_id) return data;
  const s = data.status;
  const shown = "head_sha" in s ? s.url === url && s.head_sha === merge.head
    : s.state === "unknown" && data.merge?.url === url && data.merge.head === merge.head;
  return shown && !older(data.merge, merge) ? { ...data, merge } : data;
}

const older = (kept: PrMerge | null | undefined, m: PrMerge) =>
  !!kept && kept.boot_id === m.boot_id && kept.url === m.url && kept.head === m.head && m.rev < kept.rev;

/** A panel read, keeping the `merge` the panel holds when the read's is older: a poll the engine answered before a
 * merge started never draws idle over it. */
export function newest(kept: PrPanelData | undefined, got: PrPanelData): PrPanelData {
  return got.merge && kept?.merge && older(kept.merge, got.merge) ? { ...got, merge: kept.merge } : got;
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const short = (sha: string) => sha.slice(0, 7);
const methodName: Record<MergeMethod, string> = { merge: "Merge commit", squash: "Squash", rebase: "Rebase" };
const methodSays: Record<MergeMethod, string> = {
  merge: "with a merge commit",
  squash: "as one squashed commit",
  rebase: "rebased onto it",
};
/** What a merge that is not idle says while GitHub cannot be read. */
const awayWords: Record<PrMerge["state"], string> = {
  idle: "",
  merging: "A merge is waiting on GitHub.",
  queued: "The merge is queued on GitHub.",
  merged: "The merge landed.",
  refused: "GitHub refused the merge.",
  unknown: "GitHub did not answer the merge. Refresh to check.",
};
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

/** Where the engine's merge of the shown head stands; anything but an open request is idle. */
function mergePhase(s: PrStatus, m: PrMerge | null) {
  const live = s.state === "open" || s.state === "draft";
  return live && m?.url === s.url && m.head === s.head_sha ? m.state : "idle";
}

/** The request's word and its actions: the engine's merge state for the shown head when it is not idle, else
 * whether GitHub says it can merge. Merge opens a confirmation bound to the request, head, base, method and branch
 * default it opened on: a read that changes any of them, or whether it can merge, closes it. */
function MergeBlock({ s, m, thread, refresh, onMerge }: {
  s: PrStatus;
  m: PrMerge | null;
  thread: number;
  refresh: () => void;
  onMerge: (m: PrMerge) => void;
}) {
  // `method` is the person's pick among `methods`, which with the default `start` it opened on bind the question.
  const [ask, setAsk] = useState<{
    url: string; head: string; base: string; method: MergeMethod; start: MergeMethod; methods: string; seed: boolean;
    drop: boolean;
  }>();
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string>();
  const live = s.state === "open" || s.state === "draft";
  const mine = m?.url === s.url && m.head === s.head_sha ? m : null;
  const phase = mergePhase(s, m);
  // No method GitHub reported means no merge from here, whatever else the engine said.
  const unsaid = phase === "idle" && !!mine && mine.method === null;
  const can = phase === "idle" && !!mine?.can_merge && !unsaid && !sending;
  const confirming = !!(ask && mine && can && ask.url === s.url && ask.head === mine.head && ask.base === s.base
    && ask.start === mine.method && ask.methods === mine.methods.join() && mine.methods.includes(ask.method)
    && ask.seed === mine.delete_branch);
  // Only a repository that leaves its branches alone, with no required queue, lets the person choose.
  const choose = !!mine && !mine.delete_branch && !mine.merge_queue;
  useEffect(() => {
    if (ask && !confirming) setAsk(undefined);
  }, [ask, confirming]);
  useEffect(() => setError(undefined), [s.head_sha, phase]);
  async function send(confirmed: { method: MergeMethod; drop: boolean }) {
    const drop = confirmed.drop;
    if (!mine) return;
    setAsk(undefined);
    setSending(true);
    setError(undefined);
    try {
      onMerge(await rpc("pr_merge", {
        thread_id: thread, url: s.url, head: mine.head, base: s.base, method: confirmed.method, delete_branch: choose && drop,
        delete_branch_default: mine.delete_branch,
      }));
    } catch (e) {
      setError(reason(e));
    } finally {
      setSending(false);
    }
  }
  const [statusWord, statusTone] = stateWord(s);
  const [word, tone]: [string, string] =
    phase === "merged" ? ["Merged", "done"]
    : phase === "merging" ? ["Merging", "wait"]
    : phase === "queued" ? ["Queued", "wait"]
    : phase === "refused" ? ["Merge refused", "bad"]
    : phase === "unknown" ? ["Merge status unknown", "wait"]
    : [statusWord, statusTone];
  const message =
    phase === "merged" ? <>Merged into <span className="mono">{s.base}</span></>
    : phase === "merging" ? "Waiting for GitHub to answer"
    : phase === "queued" ? <>Merges into <span className="mono">{s.base}</span> when GitHub's queue reaches it</>
    : phase === "refused" ? mine?.reason?.replace(/\.+$/, "")
    : phase === "unknown" ? "GitHub did not answer. Refresh to check."
    : unsaid && s.mergeability === "ready" ? "GitHub did not say how this repository merges. Merge it on GitHub."
    : s.mergeability === "conflicts" ? <><span className="mono">{s.head}</span> conflicts with <span className="mono">{s.base}</span></>
    : s.mergeability === "merged" ? <>Merged into <span className="mono">{s.base}</span></>
    : stateNote(s);
  const onGitHub = (
    <button type="button" className="sq" disabled={s.mergeability !== "ready" || !s.url} onClick={() => open(s.url)}>
      <ExternalLink />
      Merge on GitHub
    </button>
  );
  return (
    <>
      <div className="prState" data-tone={tone}>
        <div>
          <b>{phase === "merging" && <Ring />}{word}</b>
          {message && <span role={phase === "refused" ? "alert" : undefined}>{message}</span>}
        </div>
        {live && !confirming && (phase === "idle" ? (
          <div className="prButtons">
            <button type="button" className="sq solid" disabled={!can}
              onClick={() => mine?.method && setAsk({
                url: s.url, head: mine.head, base: s.base, method: mine.method, start: mine.method,
                methods: mine.methods.join(), seed: mine.delete_branch, drop: false,
              })}>
              <GitPullRequest />
              Merge
            </button>
            {onGitHub}
          </div>
        ) : (phase === "refused" || phase === "unknown") && (
          <div className="prButtons">
            <button type="button" className="sq" onClick={() => refresh()}>
              <RefreshCw />
              Refresh
            </button>
            {onGitHub}
          </div>
        ))}
      </div>
      {confirming && ask && mine && (
        <div className="prConfirm" role="group" aria-label="Confirm merge">
          <p>
            Merge #{s.number} into <span className="mono">{s.base}</span> {methodSays[ask.method]}, at{" "}
            <span className="mono">{short(mine.head)}</span>?
          </p>
          {mine.methods.length > 1 && (
            <div className="prMethods" role="radiogroup" aria-label="Merge method" onKeyDown={(e) => {
              const at = mine.methods.indexOf(ask.method), n = mine.methods.length;
              const to = { ArrowRight: at + 1, ArrowDown: at + 1, ArrowLeft: at - 1, ArrowUp: at - 1, Home: 0, End: n - 1 }[e.key];
              if (to === undefined) return;
              e.preventDefault();
              const k = mine.methods[(to + n) % n];
              setAsk({ ...ask, method: k });
              e.currentTarget.querySelector<HTMLElement>(`[data-method="${k}"]`)?.focus();
            }}>
              {mine.methods.map((k) => (
                <button key={k} type="button" role="radio" aria-checked={ask.method === k} data-method={k}
                  tabIndex={ask.method === k ? 0 : -1} onClick={() => setAsk({ ...ask, method: k })}>
                  {methodName[k]}
                </button>
              ))}
            </div>
          )}
          {mine.delete_branch ? <p className="prQuiet">This repository deletes the branch after merge.</p>
            : choose && (
              <label className="prSwitch">
                <span>Delete the branch on GitHub</span>
                <button type="button" role="switch" aria-checked={ask.drop} aria-label="Delete the branch on GitHub"
                  onClick={() => setAsk({ ...ask, drop: !ask.drop })}>
                  <i />
                </button>
              </label>
            )}
          <div className="prButtons">
            <button type="button" className="sq solid" onClick={() => void send(ask)}>
              <GitPullRequest />
              Merge
            </button>
            <button type="button" className="sq" onClick={() => setAsk(undefined)}>Cancel</button>
          </div>
        </div>
      )}
      {error && <p className="prError" role="alert">{error}</p>}
    </>
  );
}

export function PrView({ data, thread, refresh, onMerge = () => {} }: {
  data?: PrPanelData;
  thread: number;
  refresh: () => void;
  onMerge?: (m: PrMerge) => void;
}) {
  const detail = data?.detail && "threads" in data.detail ? data.detail : undefined;
  if (!data) return <div className="prEmpty"><Ring /><b>Reading the pull request...</b></div>;
  const s = data.status;
  if (s.state === "none")
    return (
      <div className="prEmpty">
        <GitPullRequest />
        <b>No pull request yet</b>
        <p>When this thread's agent opens one, it shows here with its checks and reviews.</p>
      </div>
    );
  if (s.state === "unknown")
    return (
      <>
        <div className="prEmpty">
          <Warning />
          <b>GitHub could not be read</b>
          <p>{s.why.startsWith("gh is not signed in") ? "GitHub CLI isn't signed in" : s.why.replace(/\.+$/, "")}. The watch sends nothing until GitHub is reachable.</p>
          {data.merge && data.merge.state !== "idle" && <p>{awayWords[data.merge.state]}</p>}
          <button type="button" className="sq" onClick={() => refresh()}>
            <RefreshCw />
            Try again
          </button>
        </div>
        {data.watch.watching && <Watch watch={data.watch} thread={thread} done={refresh} />}
      </>
    );
  const live = s.state === "open" || s.state === "draft";
  const failed = data.detail && "error" in data.detail ? data.detail.error : undefined;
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
      <MergeBlock key={JSON.stringify([data.merge?.boot_id, s.url, s.head_sha])}
        s={s} m={data.merge ?? null} thread={thread} refresh={refresh} onMerge={onMerge} />
      {failed && (
        <div className="prNotice" role="alert">
          <Warning />
          <div>
            <b>Details could not be read</b>
            <span>{failed.replace(/\.+$/, "")}. Merge waits for a read that works.</span>
          </div>
          {/* A merge it cannot confirm already offers Refresh above: one read, one button. */}
          {!["refused", "unknown"].includes(mergePhase(s, data.merge ?? null)) && (
            <button type="button" className="sq" onClick={() => refresh()}>
              <RefreshCw />
              Refresh
            </button>
          )}
        </div>
      )}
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
  const boot = useRef<string>(undefined);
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
    boot.current = got.merge?.boot_id;
    setData((kept) => newest(kept, got));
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
      if (String(payload?.thread_id) !== thread || away()) return;
      if (topic === "thread://pr_merge") {
        if (boot.current && payload.merge.boot_id !== boot.current) return void read();
        setData((d) => withMerge(d, payload.url, payload.merge));
        if (payload.merge?.state === "merged" || payload.merge?.state === "queued") void read();
      } else if (topic === "thread://pr_watch" || topic === "thread://worktree") void read();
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
        wait.current = POLL_MIN;
        void read();
      }} onMerge={(m) => {
        if (!active.current || !data || !("url" in data.status)) return;
        const url = data.status.url;
        setData((d) => withMerge(d, url, m));
      }} />
    </div>
  );
}
export default PrPanel;
