import { useEffect, useRef, useState } from "react";
import { reason, rpc, subscribe, type Data, type HistoryItem, type Imported } from "./api";

export function seenKeys(items: HistoryItem[]) {
  return [...new Set(items.flatMap(i => [i.key, i.key.split(":")[0] + ":" + i.file]))];
}

type Folder = { sensitive?: boolean; path: string; name: string; count: number; at: number };
export function projects(items: HistoryItem[]) {
  const folders = new Map<string, Folder>();
  for (const { path, at, sensitive } of items) {
    const folder = folders.get(path) ?? { path, sensitive, name: path.split(/[\\/]/).filter(Boolean).at(-1) || path, count: 0, at };
    folder.count++;
    folder.at = Math.max(folder.at, at);
    folders.set(path, folder);
  }
  return [...folders.values()].sort((a, b) => b.at - a.at);
}

const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
export function ProjectList({ folders, excluded, toggle }: {
  folders: Folder[];
  excluded: Set<string>;
  toggle: (path: string) => void;
}) {
  return <div className="scroll historyList">
    {folders.map(({ path, name, count, at, sensitive }) => (
      <label key={path}>
        <input type="checkbox" checked={!excluded.has(path)} onChange={() => toggle(path)} />
        <span className="min-w-0">
          <strong className="block truncate">{name}</strong>
          <code title={path}>{path}</code>
          {sensitive && <small>Root or home folder. Select only if you recognize this project.</small>}
        </span>
        <span className="text-right num whitespace-nowrap">
          {count} {count === 1 ? "thread" : "threads"}
          <small className="block">Last active {date.format(at)}</small>
        </span>
      </label>
    ))}
  </div>;
}

export default function HistorySheet({ first, visible, ready, background, backgroundFailure, close, finish }: {
  first: boolean;
  visible: boolean;
  ready: () => void;
  background: () => void;
  backgroundFailure: (message: string) => void;
  close: () => void;
  finish: (thread: string | null, note: string, batch: string | null) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [excluded, exclude] = useState(new Set<string>());
  const [more, setMore] = useState(false);
  const [loading, load] = useState(true);
  const [error, fail] = useState("");
  const [progress, update] = useState<{done:number; total:number}>();
  const [oversized, countOversized] = useState(0);
  const folders = projects(items);
  const count = folders.length - excluded.size;

  useEffect(() => {
    if (visible) dialog.current?.showModal();
    else dialog.current?.close();
  }, [visible]);

  async function dismiss() {
    if (first) await rpc("first_run_set_done", { done: true });
    close();
  }
  async function scan() {
    load(true);
    fail("");
    try {
      const page = await rpc("history.list", { seen: seenKeys(items) });
      if (first && !dialog.current?.open && !items.length && !page.items.length && !page.oversized) return await dismiss();
      const known = new Set(items.map(i => i.path));
      exclude(prev => new Set([...prev, ...page.items.filter(i => i.sensitive && !known.has(i.path)).map(i => i.path)]));
      countOversized(page.oversized || 0);
      setItems([...items, ...page.items]);
      setMore(page.more);
      if (first && !items.length) ready();
    } catch (e) {
      if (first && !items.length && !dialog.current?.open) close();
      else fail(reason(e));
    } finally {
      load(false);
    }
  }
  useEffect(() => { void scan(); }, []);
  async function bring() {
    const selected = items.filter(i => !excluded.has(i.path));
    update({ done: 0, total: selected.length });
    const stop = subscribe("history://progress", update);
    fail("");
    try {
      const { added, failed, thread, batch } = await rpc("history.import", { items: selected });
      const open = dialog.current?.open;
      await dismiss();
      const note = added ? `Imported ${added} ${added === 1 ? "thread" : "threads"}` : "No new threads";
      if (!open && failed) {
        backgroundFailure(added ? note + ". Couldn’t read " + failed + "." : "Import failed. Check your folders and try again.");
        return;
      }
      finish(open ? thread : null, failed ? note + ". Couldn’t read " + failed + "." : note, batch);
    } catch (e) {
      if (!dialog.current?.open) {
        backgroundFailure("Import failed. Try importing your projects again.");
        return;
      }
      fail(reason(e));
      update(undefined);
    } finally {
      stop();
    }
  }
  const cancel = () => {
    if (!progress) return void dismiss().catch(e => fail(reason(e)));
    dialog.current?.close();
    background();
  };
  return <dialog ref={dialog} className="updateSheet historySheet" aria-labelledby="historyTitle"
    onCancel={e => { e.preventDefault(); cancel(); }} onKeyDown={e => e.stopPropagation()}>
    <div className="updateJump">
      <b id="historyTitle">Bring in your work from Claude Code and Codex</b>
    </div>
    <div>
      <p>Choose projects to add as read-only conversations on this computer.</p>
      {oversized > 0 && <p>{oversized} {oversized === 1 ? "transcript" : "transcripts"} over 32 MB skipped.</p>}
      {error && <p role="alert">{error}</p>}
    </div>
    {folders.length > 0 && <ProjectList folders={folders} excluded={excluded} toggle={path => {
      if (progress) return;
      const next = new Set(excluded);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      exclude(next);
    }} />}
    <div className="updateFoot">
      {progress ? <>
        <span role="status" className="num">Importing {progress.done} of {progress.total} threads…</span>
        <button className="sq row ml-auto" onClick={cancel}>Run in background</button>
      </> : <>
        {loading ? <span role="status">Finding threads…</span> :
          more || error ? <button className="sq row" onClick={scan}>{error ? "Try again" : "Load older threads"}</button> :
          !count && !items.length ? <span>No local threads found.</span> : null}
        <button className="sq row ml-auto" onClick={cancel}>{first ? "Skip" : "Close"}</button>
        {!!folders.length && <button className="sq solid" disabled={!count || loading} onClick={bring}>
          Import {count} {count === 1 ? "project" : "projects"}
        </button>}
      </>}
    </div>
  </dialog>;
}

export function summary(messages: Data[]) {
  const reply = messages.findLastIndex(m => m.role === "agent");
  if (reply < 1) return "";
  const question = messages.slice(0, reply).findLast(m => m.role === "user");
  const excerpt = (body?: string) => {
    const text = body?.trim() || "";
    return text.length > 460 ? text.slice(0, 460) + "…" : text;
  };
  const ask = excerpt(question?.body), answer = excerpt(messages[reply].body);
  if (!ask || !answer) return "";
  return ["Previous conversation (quoted for context):", "Question: " + ask, "Reply: " + answer, "", ""].join("\n");
}

export function ImportedThread({ source, messages, start }: {
  source: Imported;
  messages: Data[];
  start: (draft: string) => void;
}) {
  return <>
    <div className="scroll transcript imported">
      <div className="measure">
        {source.truncated && <small>Showing the 2,000 most recent messages.</small>}
        {messages.map(m => m.role === "user"
          ? <div className="prompt" key={m.id}>{m.body}</div>
          : <article key={m.id}>{m.body}</article>)}
      </div>
    </div>
    <div className="measure updateFoot historyFoot">
      <div className="min-w-0">
        <strong>Imported from {source.provider === "claude" ? "Claude Code" : "Codex"}</strong>
        <small className="block truncate">Read-only{source.model && <span className="ml-2">{source.model}</span>}</small>
      </div>
      <button className="sq solid ml-auto" onClick={() => start(summary(messages))}>Continue in a new thread</button>
    </div>
  </>;
}
