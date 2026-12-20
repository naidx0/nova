import { useEffect, useRef, useState } from "react";
import { reason, rpc, subscribe, type Data, type HistoryItem, type Imported } from "./api";
import { notice } from "./message_base";

export function seenKeys(items: HistoryItem[]) {
  return [...new Set(items.flatMap(i => [i.key, i.key.split(":")[0] + ":" + i.file]))];
}

type Folder = { sensitive?: boolean; resolved: string; name: string; count: number; at: number };
export function projects(items: HistoryItem[]) {
  const folders = new Map<string, Folder>();
  for (const { resolved, at, sensitive } of items) {
    const folder = folders.get(resolved) ?? { resolved, sensitive, name: resolved.split(/[\\/]/).filter(Boolean).at(-1) || resolved, count: 0, at };
    folder.sensitive ||= sensitive;
    folder.count++;
    folder.at = Math.max(folder.at, at);
    folders.set(resolved, folder);
  }
  return [...folders.values()].sort((a, b) => b.at - a.at);
}

const date = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });
export function ProjectList({ folders, excluded, toggle }: {
  folders: Folder[];
  excluded: Set<string>;
  toggle: (resolved: string) => void;
}) {
  return <div className="scroll historyList">
    {folders.map(({ resolved, name, count, at, sensitive }) => (
      <label key={resolved}>
        <input type="checkbox" checked={!excluded.has(resolved)} onChange={() => toggle(resolved)} />
        <span className="min-w-0">
          <strong className="block truncate">{name}</strong>
          <code title={resolved}>{resolved}</code>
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

export default function HistorySheet({ first, visible, setup, addProvider, connectComputer, ready, background, backgroundFailure, close, finish }: {
  first: boolean;
  visible: boolean;
  setup?: { needsProvider: boolean; open: (tab: "General" | "Add provider" | "Providers" | "Approvals") => void };
  addProvider?: () => void;
  connectComputer?: () => void;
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
      if (!dialog.current) return;
      if (first && !addProvider && !connectComputer && !dialog.current.open && !items.length && !page.items.length && !page.oversized) return await dismiss();
      const known = new Set(items.filter(i => i.sensitive).map(i => i.resolved));
      exclude(prev => new Set([...prev, ...page.items.filter(i => i.sensitive && !known.has(i.resolved)).map(i => i.resolved)]));
      countOversized(page.oversized || 0);
      setItems([...items, ...page.items]);
      setMore(page.more);
      if (first && !items.length) ready();
    } catch (e) {
      if (!dialog.current) return;
      if (first && !items.length && !dialog.current.open) close();
      else fail(reason(e));
    } finally {
      load(false);
    }
  }
  useEffect(() => { void scan(); }, []);
  async function bring() {
    const selected = items.filter(i => !excluded.has(i.resolved));
    update({ done: 0, total: selected.length });
    const stop = subscribe("history://progress", update);
    fail("");
    try {
      const { added, failed, thread, batch } = await rpc("history.import", { items: selected });
      const open = dialog.current?.open;
      await dismiss();
      const note = added ? `Imported ${added} ${added === 1 ? "thread" : "threads"}` : "No new threads";
      // Nothing came in and some of it failed: say so wherever the person is; Settings keeps its own line too.
      if (!added && failed) notice.background("import-fail", `Couldn’t import ${failed}`);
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
    if (!progress && setup) return setup.open("General");
    if (!progress) return void dismiss().catch(e => fail(reason(e)));
    dialog.current?.close();
    background();
  };
  const setupOnly = (addProvider || (first && connectComputer)) && !items.length && !oversized;
  return <dialog ref={dialog} className="updateSheet historySheet" aria-labelledby="historyTitle"
    onCancel={e => { e.preventDefault(); cancel(); }} onKeyDown={e => e.stopPropagation()}>
    <div className="updateJump">
      <b id="historyTitle">{setup || setupOnly ? "Set up Nova" : "Bring in your work from Claude Code and Codex"}</b>
    </div>
    <div className={setup ? "flex flex-col gap-3" : undefined}>
      {setup && !progress && <div className="updateFoot">
        <button className="sq row" onClick={() => setup.open(setup.needsProvider ? "Add provider" : "Providers")}>
          {setup.needsProvider ? "Add provider" : "Manage providers"}
        </button>
        <button className="sq row" onClick={() => setup.open("Approvals")}>Review permissions</button>
      </div>}
      {(!setup || items.length > 0) && <p>{setupOnly
        ? addProvider ? "Add a provider to run threads here, or connect to the workspace you already use on another computer."
          : "Connect to the workspace you already use on another computer."
        : "Choose projects to add as read-only conversations on this computer."}</p>}
      {addProvider && !setupOnly && <p>You can add a provider or connect another computer without importing projects.</p>}
      {oversized > 0 && <p>{oversized} {oversized === 1 ? "transcript" : "transcripts"} over 32 MB skipped.</p>}
      {error && <p role="alert">{error}</p>}
    </div>
    {folders.length > 0 && <ProjectList folders={folders} excluded={excluded} toggle={resolved => {
      if (progress) return;
      const next = new Set(excluded);
      if (next.has(resolved)) next.delete(resolved);
      else next.add(resolved);
      exclude(next);
    }} />}
    <div className="updateFoot">
      {progress ? <>
        <span role="status" className="num">Importing {progress.done} of {progress.total} threads…</span>
        <button className="sq row ml-auto" onClick={cancel}>Run in background</button>
      </> : <>
        {loading ? <span role="status">Finding threads…</span> :
          more || error ? <button className="sq row" onClick={scan}>{error ? "Try again" : "Load older threads"}</button> :
          !setupOnly && !count && !items.length ? <span>No local threads found.</span> : null}
        {addProvider && <button className={setupOnly ? "sq solid" : "sq row"}
          onClick={() => void dismiss().then(addProvider).catch(e => fail(reason(e)))}>Add provider</button>}
        {connectComputer && <button className={setupOnly && !addProvider ? "sq solid" : "sq row"}
          onClick={() => void dismiss().then(connectComputer).catch(e => fail(reason(e)))}>Connect computer</button>}
        <button className="sq row ml-auto" onClick={cancel}>{first || setup ? "Skip" : "Close"}</button>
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
        {source.truncated && <span className="historyLimit">Showing the 2,000 most recent messages.</span>}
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
