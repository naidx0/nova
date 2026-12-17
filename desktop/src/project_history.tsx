import { useEffect, useRef, useState } from "react";
import { reason, rpc, subscribe, type Data, type HistoryItem, type Imported } from "./api";

type Folder = { path: string; name: string; count: number; at: number };
export function projects(items: HistoryItem[]) {
  const folders = new Map<string, Folder>();
  for (const { path, at } of items) {
    const folder = folders.get(path) ?? { path, name: path.split(/[\\/]/).filter(Boolean).at(-1) || path, count: 0, at };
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
    {folders.map(({ path, name, count, at }) => (
      <label key={path}>
        <input type="checkbox" checked={!excluded.has(path)} onChange={() => toggle(path)} />
        <span className="min-w-0">
          <strong className="block truncate">{name}</strong>
          <code title={path}>{path}</code>
        </span>
        <span className="text-right num whitespace-nowrap">
          {count} {count === 1 ? "thread" : "threads"}
          <small className="block">Last active {date.format(at)}</small>
        </span>
      </label>
    ))}
  </div>;
}

export default function HistorySheet({ first, close, finish }: {
  first: boolean;
  close: () => void;
  finish: (thread: string | null, note: string) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [excluded, exclude] = useState(new Set<string>());
  const [more, setMore] = useState(false);
  const [loading, load] = useState(true);
  const [error, fail] = useState("");
  const [progress, update] = useState<{done:number; total:number}>();
  const [hidden, hide] = useState(false);
  const folders = projects(items);
  const count = folders.length - excluded.size;
  const visible = !hidden && (!first || items.length > 0);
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
      const page = await rpc("history.list", { seen: items.map(i => i.key) });
      if (first && !items.length && !page.items.length) return await dismiss();
      setItems([...items, ...page.items]);
      setMore(page.more);
    } catch (e) {
      if (first && !items.length) close();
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
      const { added, failed, thread } = await rpc("history.import", { items: selected });
      const open = dialog.current?.open;
      await dismiss();
      const note = added ? `Imported ${added} ${added === 1 ? "thread" : "threads"}` : "No new threads";
      finish(open ? thread : null, failed ? note + ". Couldn’t read " + failed + "." : note);
    } catch (e) {
      hide(false);
      fail(reason(e));
      update(undefined);
    } finally {
      stop();
    }
  }
  const cancel = () => progress ? hide(true) : void dismiss().catch(e => fail(reason(e)));
  return <dialog ref={dialog} className="updateSheet historySheet" aria-labelledby="historyTitle"
    onCancel={e => { e.preventDefault(); cancel(); }} onKeyDown={e => e.stopPropagation()}>
    <div className="updateJump">
      <b id="historyTitle">Bring in your work from Claude Code and Codex</b>
    </div>
    <p>Choose projects to add as read-only conversations on this computer.</p>
    {folders.length > 0 && <ProjectList folders={folders} excluded={excluded} toggle={path => {
      if (progress) return;
      const next = new Set(excluded);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      exclude(next);
    }} />}
    {error && <p role="alert">{error}</p>}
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
  const excerpt = (role: string) => {
    const text = messages.findLast(m => m.role === role)?.body.trim() || "";
    return text.length > 460 ? text.slice(0, 460) + "…" : text;
  };
  return ["Previous conversation (quoted for context):", "Question: " + excerpt("user"), "Reply: " + excerpt("agent"), "", ""].join("\n");
}

export function ImportedThread({ source, messages, start }: {
  source: Imported;
  messages: Data[];
  start: (draft: string) => void;
}) {
  return <>
    <div className="scroll transcript imported">
      <div className="measure">
        {messages.map(m => m.role === "user"
          ? <div className="prompt" key={m.id}>{m.body}</div>
          : <article key={m.id}>{m.body}</article>)}
      </div>
    </div>
    <div className="measure updateFoot historyFoot">
      <div className="min-w-0">
        <strong>Imported from {source.provider === "claude" ? "Claude Code" : "Codex"}</strong>
        <small className="block truncate">Read-only{source.model && " / " + source.model}</small>
      </div>
      <button className="sq solid ml-auto" onClick={() => start(summary(messages))}>Continue in a new thread</button>
    </div>
  </>;
}
