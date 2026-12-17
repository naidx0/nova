import { useEffect, useState, useRef } from "react";
import { ArrowUp, Monitor, Repo, GitBranch, Shield } from "./icons";
import { rpc, reason, type Data } from "./api";

export function Execution({ session: s }: { session: Data }) {
  const x = s.execution;
  return <div className="measure py-2 text-sm">
    <div className="flex items-center flex-wrap gap-x-4 gap-y-1">
      {x.machine && <b className="flex items-center gap-1"><Monitor />{x.machine}</b>}
      <span className="flex items-center gap-1"><Repo />{x.folder}</span>
      <span className="capitalize">{x.provider}</span>
      <span className="muted">Billed to {x.billing}</span>
      {x.git && <span className="muted flex items-center gap-1"><GitBranch />Git {x.git}</span>}
      <span>{x.connectors?.join(", ")}</span>
    </div>
    <div className="muted mt-1" aria-live="polite">{s.members.filter((m: Data) => m.key !== s.me && s.presence[m.key]).map((m: Data) =>
      <span className="mr-3" key={m.key}>{m.name} is {s.presence[m.key] === "typing" ? "typing…" : "viewing"}</span>)}</div>
  </div>;
}

// The host left out the oldest messages so the thread fits one read.
export function Earlier({ omitted }: { omitted?: number }) {
  return omitted ? <p className="muted text-sm py-2" role="status">Showing the latest messages</p> : null;
}

export function Manage({ thread, close, revision }: { thread: string; close: () => void; revision: number }) {
  const [s, set] = useState<Data>();
  const [error, fail] = useState("");
  const read = () => rpc("session.snapshot", { thread }).then(set, e => fail(reason(e)));
  useEffect(() => {
    void read();
  }, [thread, revision]);
  return <section className="my-3">
    <p className="muted">Only let people you trust send prompts. They use your tool permissions, Git identity and connected services.</p>
    <p className="muted">Guests can browse this thread's files and uncommitted changes, read only.</p>
    {([["terminal", "Let guests watch this thread's terminal output"], ["preview", "Let guests see this thread's preview"]] as const).map(([what, words]) =>
      <label className="flex items-center gap-2" key={what}><input type="checkbox" checked={!!s?.workspace?.[what]} disabled={!s}
        onChange={e => rpc("session.workspace.set", { thread, [what]: e.target.checked }).then(read, err => fail(reason(err)))} />{words}</label>)}
    {s?.members.filter((m: Data) => m.key !== s.me).map((m: Data) =>
      <label key={m.key}>{m.name}<select value={m.access} onChange={e =>
        rpc("session.member.set_access", { thread, member: m.key, access: e.target.value }).then(read, err => fail(reason(err)))}>
        <option value="view">View only</option><option value="send">Send prompts</option>
        <option value="control">Send, stop and decide once</option>
      </select><button type="button" className="sq" onClick={() =>
        rpc("session.member.remove", { thread, member: m.key }).then(read, e => fail(reason(e)))}>Remove</button></label>)}
    <button type="button" className="sq" onClick={() => rpc("session.unshare", { thread }).then(close, e => fail(reason(e)))}>Stop sharing</button>
    {error && <p role="alert">{error}</p>}
  </section>;
}

// A poll started before a send was acknowledged cannot report that prompt missing.
export function checkReceipts(ids: string[], before: string[], receipts: Record<string, string>) {
  let dropped = false;
  const waiting = ids.filter(id => {
    if (!before.includes(id) || receipts[id] === "queued") return true;
    if (receipts[id] !== "sent") dropped = true;
    return false;
  });
  return { waiting, dropped };
}

export function watchPresence(
  thread: string, guest: boolean, state: () => "typing" | "viewing", show: (next?: Data) => void,
) {
  let live = true, timer: ReturnType<typeof setTimeout>;
  let visible = false;
  let reading = false;
  let catchUp = false;
  async function read() {
    if (!live || document.visibilityState !== "visible") return;
    reading = true;
    try {
      const next = await rpc("session.presence", { thread, state: state() });
      if (live) show(next);
    } catch {
      if (live) show(undefined);
    }
    reading = false;
    if (!live || document.visibilityState !== "visible") return;
    if (catchUp) {
      catchUp = false;
      void read();
    } else {
      timer = setTimeout(read, guest ? 450 : 1200);
    }
  }
  function visibilityChanged() {
    const next = document.visibilityState === "visible";
    if (next === visible) return;
    visible = next;
    clearTimeout(timer);
    // Guest reads hold a snapshot lock, so let any in-flight read finish first.
    catchUp = visible && reading;
    if (visible && !reading) void read();
  }
  document.addEventListener("visibilitychange", visibilityChanged);
  visibilityChanged();
  return () => {
    live = false;
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", visibilityChanged);
    void rpc("session.presence", { thread, state: "away" }).catch(() => {});
  };
}

export default function Session({ thread, guest, typing }: { thread: string; guest: boolean; typing: number }) {
  const [s, show] = useState<Data>();
  const [text, type] = useState("");
  const [error, fail] = useState("");
  const [busy, work] = useState(false);
  const writing = useRef(false);
  const retry = useRef("");
  const pendingKey = "session-pending-" + thread;
  const pending = useRef<string[]>(JSON.parse(localStorage.getItem(pendingKey) || "[]"));
  const [notice, tell] = useState("");
  function remember(ids: string[]) {
    pending.current = ids;
    localStorage.setItem(pendingKey, JSON.stringify(ids));
  }
  const scroll = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    if (scroll.current && follow.current) scroll.current.scrollTop = scroll.current.scrollHeight;
  }, [s]);
  useEffect(() => {
    writing.current = !!typing || !!text;
    const timer = setTimeout(() => { writing.current = false; }, 3000);
    return () => clearTimeout(timer);
  }, [text, typing]);
  useEffect(() => {
    let sentBeforeRead: string[];
    return watchPresence(thread, guest, () => {
      sentBeforeRead = pending.current;
      return writing.current ? "typing" : "viewing";
    }, next => {
      show(next);
      if (next && guest && pending.current.length) {
        const { waiting, dropped } = checkReceipts(pending.current, sentBeforeRead, next.receipts);
        if (dropped) tell("A queued prompt was cancelled or the host restarted. Check the thread before sending it again.");
        if (waiting.length !== pending.current.length) remember(waiting);
      }
    });
  }, [thread, guest]);
  async function act(op: Promise<boolean>, sent = "") {
    work(true);
    fail("");
    try {
      await op;
      if (sent) {
        remember([...pending.current, sent]);
        retry.current = "";
        type("");
      }
    }
    catch (e) { fail(reason(e)); }
    finally { work(false); }
  }
  if (!s) return <p className="measure muted">{guest && pending.current.length
    ? "Disconnected. A queued prompt may have been dropped. Check the thread when the host reconnects."
    : "Connecting to the shared thread…"}</p>;
  const control = s.access === "control";
  return <>
    <Execution session={s} />
    {!guest && s.queue.map((item: Data) => <div className="measure line" key={item.id}>
      <span className="grow truncate" title={item.text}>Queued by {item.author} / {item.text}</span>
      <button className="sq" disabled={busy} onClick={() => act(rpc("session.cancel", { thread, id: item.id }))}>Cancel</button>
    </div>)}
    {!guest && error && <p role="alert">{error}</p>}
    {guest && <>
      <div className="grow overflow-auto" ref={scroll} onScroll={({ currentTarget: el }) => {
        follow.current = el.scrollHeight - el.clientHeight - el.scrollTop < 64;
      }}>
        <div className="measure">
          <Earlier omitted={s.omitted} />
          {s.messages.map((m: Data) => <section key={m.id} className="py-3">
            <b className={m.role === "agent" ? "capitalize" : ""}>{m.author}</b>{m.host && <small className="muted ml-2">Host</small>}<p className="whitespace-pre-wrap break-words">{m.body}</p>
          </section>)}
          {s.run_id && !s.approvals.length && <small className="muted">Working…</small>}
        </div>
      </div>
      <div className="measure composerArea">
        {s.approvals.map((q: Data) => <div className="approval flex items-center gap-2 flex-wrap" key={q.id}>
          <Shield className="text-(color:--plan)" />
          <b className="grow min-w-0 break-words">{q.label}</b>
          {control && (["deny", "allow"] as const).map(decision => <button className={decision === "allow" ? "primary" : ""} disabled={busy} key={decision}
            onClick={() => act(rpc("session.answer", { thread, decision, run_id: s.run_id, approval_id: q.id }))}>
            {decision === "deny" ? "Deny" : "Allow once"}</button>)}</div>)}
        {notice && <p role="status">{notice}</p>}
        {pending.current.length > 0 && <p className="muted">Queued for the next turn</p>}
        {error && <p role="alert">{error}</p>}
        {s.access === "view" ? <p className="muted">View only. {s.host} can give you access to the agent.</p> :
          <form className="composer" onSubmit={e => {
            e.preventDefault();
            if (busy || !text.trim()) return;
            const client_id = retry.current ||= crypto.randomUUID();
            tell("");
            void act(rpc("session.send", { thread, text, client_id }), client_id);
          }}>
            <textarea className="w-full" value={text} disabled={busy} onChange={e => { retry.current = ""; type(e.target.value); }}
              onKeyDown={e => { if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); e.currentTarget.form?.requestSubmit(); } }}
              placeholder={"Ask " + s.execution.provider + " on " + s.execution.machine} />
            <div className="composeBar">
              {control && s.run_id && <button type="button" className="task" disabled={busy}
                onClick={() => act(rpc("session.stop", { thread, run_id: s.run_id }))}>Stop</button>}
              <button className="primary send" title="Send" aria-label="Send" disabled={busy || !text.trim()}><ArrowUp /></button>
            </div>
          </form>}
      </div>
    </>}
  </>;
}
