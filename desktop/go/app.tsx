// Nova on a phone: the threads of one computer, the open thread, its questions, a new thread and the plans' usage. The
// conversation is the desktop's own transcript; everything around it is laid out for a thumb.
import "../src/pages_v2.css";
import "../src/theme.css";
import "./go.css";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import { call, effortLabel, modelLabels, queries, reason, rpc, useLive, useQuery, type Data, type DesktopRpc, type Home,
  type Panel, type Provider, type Change, type Subagent, type Thread, type TurnArtifact, type UsageSnapshot } from "../src/api";
import { Activity, Archive, ArrowLeft, ArrowUp, Check, CheckCircle, ChevronDown, ChevronRight, Computer as ComputerIcon,
  Dots, Ellipsis, Pin, Plus, Ring, Shimmer, Square, Trash, WifiSlash, X } from "../src/icons";
import { duration, Follow, notice, Toasts } from "../src/message_base";
import { asTokens, asUsd, Figure, PlanBreakdown } from "../src/quota";
import { ago, rowState, type RowState } from "../src/row_state";
import { Approval, Transcript } from "../src/thread";
import type { Session } from "./boot";
import { mergedHomes, type SharedHome, type Link } from "./link";
import { Changes, Count, sum } from "./changes";
import { extended, joined, type Page } from "./history";
import { Orb } from "./orb";
import { Sky, type Moon } from "./sky";
import { choose, forget, saved, slot } from "./store";
import { PasteCode } from "./welcome";

const Reply = lazy(() => import("../src/markdown"));
type Place = { page: "threads" | "new" | "usage" } | { page: "thread"; id: string };
type Go = (to: Place) => void;
const PAGE = 60;
const words: Record<RowState, string> = { NeedsYou: "Needs you", Working: "Working", Waiting: "Waiting", Failed: "Failed",
  Stopped: "Stopped", Done: "Done", Idle: "" };

// When this device last opened each thread: a finished one says Done here until it is read here.
const seenAt = (): Record<string, number> => {
  try {
    return JSON.parse(localStorage.getItem(slot("seen")) || "{}") || {};
  } catch {
    return {};
  }
};
function see(id: string) {
  const all = Object.entries({ ...seenAt(), [id]: Date.now() }).sort((a, b) => b[1] - a[1]).slice(0, 200);
  localStorage.setItem(slot("seen"), JSON.stringify(Object.fromEntries(all)));
}
const asked = (home: Home | undefined, id: string) => (home?.pending ?? []).filter((q) => String(q.item.thread_id) === id);
const refreshThread = (id?: string) => queries.refresh(["home", "detail"], id);

function Sheet({ title, close, children }: React.PropsWithChildren<{ title: string; close: () => void }>) {
  const el = useRef<HTMLDialogElement>(null);
  useEffect(() => el.current!.showModal(), []);
  return (
    <dialog ref={el} className="goSheet" aria-label={title} onClose={close}
      onClick={(e) => e.target === el.current && el.current!.close()}>
      <div>
        <header><b className="truncate">{title}</b>
          <button className="round" title="Close" onClick={() => el.current!.close()}><X /></button></header>
        {children}
      </div>
    </dialog>
  );
}

// The strip that says the computer is away. What was read stays on screen and can still be read.
function Away({ link }: { link: Link }) {
  const state = useSyncExternalStore(link.subscribe, link.getState);
  const [shown, show] = useState(false);
  useEffect(() => {
    if (state.at === "online") return show(false);
    // A link that comes straight back is not worth a word.
    const t = setTimeout(() => show(true), 1500);
    return () => clearTimeout(t);
  }, [state.at]);
  if (!shown || state.at === "online") return null;
  return (
    <button className="away" onClick={() => void link.check()}>
      <WifiSlash /><span className="truncate">{state.why || (state.name || "Your computer") + " is not answering"}</span><b>Try now</b>
    </button>
  );
}

function Row({ t, home, go, seen }: { t: Thread; home: Home; go: Go; seen: Record<string, number> }) {
  const state = rowState(t, asked(home, t.id).length > 0, seen[t.id]);
  const live = state === "Working" || state === "Waiting";
  return (
    <button className="goRow" data-state={state} onClick={() => go({ page: "thread", id: t.id })}>
      <span className="goMeta">
        <span className="truncate">{t.workspace || "No project"}</span>
        <span className="goState">
          {live && <Ring />}
          {live ? <Shimmer text={words[state]} /> : words[state]}
          <time>{state === "Working" ? duration(t.elapsed_secs) : ago(t.last_at_ms)}</time>
        </span>
      </span>
      <span className="goTitle">{t.title}</span>
    </button>
  );
}

// Only the list reads other hosts. Opening a row switches the whole page before a detail or write.
function useOtherHomes(link: Link) {
  const [homes, set] = useState<SharedHome[]>([]);
  const peers = link.others;
  useEffect(() => {
    set([]);
    let stopped = false;
    const links = peers.map(({ host, name, open }) => {
      const peer = open();
      let reading = false;
      let dirty = false;
      const refresh = async () => {
        if (reading) { dirty = true; return; }
        reading = true;
        try {
          const home = await peer.call<Home>("home");
          if (!stopped && Array.isArray(home?.workbench?.threads) && Array.isArray(home.pending))
            set(all => [...all.filter(h => h.host !== host), { host, name, home }]);
        } catch { /* This host can be offline while the rest answer. */ }
        reading = false;
        if (dirty && !stopped) { dirty = false; void refresh(); }
      };
      peer.listen(({ topic }) => {
        if (topic === "online" || topic?.startsWith("threads://") || topic?.startsWith("queue://")) void refresh();
      });
      void peer.run();
      return peer;
    });
    const check = () => { if (!document.hidden) for (const peer of links) void peer.check(); };
    window.addEventListener("online", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      stopped = true;
      window.removeEventListener("online", check);
      document.removeEventListener("visibilitychange", check);
      for (const peer of links) peer.end();
    };
  }, [peers]);
  return homes;
}

function Threads({ home: local, error, go: here, link, computers }: {
  home?: Home; error?: string; go: Go; link: Link; computers: () => void;
}) {
  const state = useSyncExternalStore(link.subscribe, link.getState);
  const others = useOtherHomes(link);
  const merged = local && mergedHomes(local, others);
  const home = merged?.home;
  const go: Go = to => {
    const owner = to.page === "thread" && merged?.owners.get(to.id);
    if (!owner) return here(to);
    choose(owner.host);
    history.replaceState({ page: "thread", id: owner.id, host: owner.host }, "");
    location.reload();
  };
  const [settled, showSettled] = useState(false);
  const seen = seenAt();
  const all = home?.workbench.threads ?? [];
  const threads = all.filter((t) => settled || !t.settled).sort((a, b) =>
    Number(b.pinned) - Number(a.pinned) || (b.last_at_ms ?? 0) - (a.last_at_ms ?? 0));
  const groups: [string, Thread[]][] = [["Needs you", []], ["Working", []], ["Threads", []]];
  for (const t of threads) {
    const s = rowState(t, !!home && asked(home, t.id).length > 0);
    groups[s === "NeedsYou" ? 0 : s === "Working" || s === "Waiting" ? 1 : 2][1].push(t);
  }
  const hidden = all.filter((t) => t.settled).length;
  // The newest dozen fit the sky with room between them; what waits on the person always does.
  const key = JSON.stringify([...groups[0][1], ...groups[1][1], ...groups[2][1]].filter((t) => !t.settled).slice(0, 12)
    .map((t): Moon => ({ id: t.id, title: t.title, state: rowState(t, asked(home, t.id).length > 0, seen[t.id]) })));
  const moons = useMemo<Moon[]>(() => JSON.parse(key), [key]);
  const [needs, works] = [groups[0][1].length, groups[1][1].length];
  const word = !home ? "" : needs ? needs + (needs === 1 ? " needs you" : " need you") : works ? works + " working" : "All quiet";
  return (
    <>
      <header className="goBar">
        <button className="host" onClick={computers}>
          <i data-on={state.at === "online"} aria-hidden />
          <span className="truncate">{state.name || "Your computer"}</span><ChevronDown />
        </button>
        <button className="round" title="Usage" onClick={() => go({ page: "usage" })}><Activity /></button>
      </header>
      <Away link={link} />
      <main className="goScroll list">
        {!home && !error && <div className="hush"><Dots /> Reading your threads</div>}
        {error && !home && <p role="alert">{error}</p>}
        {!!moons.length && <div className="skyBox">
          <Sky moons={moons} online={state.at === "online"} open={(id) => go({ page: "thread", id })} />
          <h1 data-needs={needs > 0}>{word}{needs > 0 && works > 0 && <small>{works} working</small>}</h1>
        </div>}
        {groups.map(([name, rows]) => !!rows.length && (
          <section key={name} data-group={name}>
            <h2>{name}<span>{rows.length}</span></h2>
            {rows.map((t) => <Row key={t.id} t={t} home={home!} go={go} seen={seen} />)}
          </section>
        ))}
        {home && !threads.length && <div className="hush">Nothing here yet. Start the first thread below.</div>}
        {hidden > 0 && <button className="more" onClick={() => showSettled(!settled)}>
          {settled ? "Hide settled" : "Show " + hidden + " settled"}</button>}
      </main>
      <div className="goFoot">
        <button className="ask" onClick={() => go({ page: "new" })}><span>What should we build?</span><i><Plus /></i></button>
      </div>
    </>
  );
}

function Computers({ close }: { close: () => void }) {
  const { computers, current } = saved();
  const [adding, add] = useState(false);
  const pick = (then: () => void) => { then(); location.reload(); };
  return (
    <Sheet title="Computers" close={close}>
      {computers.map((c) => {
        const on = c.host === (current ?? computers[0].host);
        return (
          <div className="sheetRow" key={c.host}>
            <button className="wide" aria-pressed={on} onClick={() => on ? close() : pick(() => choose(c.host))}>
              <ComputerIcon /><span className="truncate grow">{c.name || "Computer"}</span>{on && <Check />}
            </button>
            <button className="round" title={"Forget " + (c.name || "this computer")} onClick={() => {
              if (confirm("Forget " + (c.name || "this computer") + " on this device? You can scan its code again.")) pick(() => forget(c.host));
            }}><Trash /></button>
          </div>
        );
      })}
      {adding ? <PasteCode /> : <button className="wide" onClick={() => add(true)}><Plus />Add a computer</button>}
      {adding && <p className="note">Or point the camera at the code in Settings, Phone and computers on that computer.</p>}
    </Sheet>
  );
}

// The text box at the foot of a thread. While a turn runs, words steer it; with nothing typed the button stops it.
function Composer({ thread, seat, running, sent }: {
  thread: string; seat?: Data; running: boolean; sent: (text?: string) => void;
}) {
  const draft = slot("draft-" + thread);
  const [text, type] = useState(() => sessionStorage.getItem(draft) ?? "");
  const [busy, hold] = useState(false);
  const write = (v: string) => { type(v); sessionStorage.setItem(draft, v); };
  const stops = running && !text.trim();
  async function send() {
    const said = text.trim();
    if (busy || (!stops && !said)) return;
    hold(true);
    try {
      if (stops) {
        const turn = queries.turn(thread);
        await rpc("stop", { thread });
        queries.finish(thread, turn);
      } else {
        write("");
        sent(said);
        await rpc("send", { thread_id: thread, worktree: false, provider: seat?.agent, model: seat?.model ?? "", effort: seat?.effort ?? "", text: said });
      }
      refreshThread(thread);
    } catch (e) {
      if (!stops) {
        sent();
        // Words typed since are the draft now; the failed ones come back only to an empty box.
        type((now) => now || said);
        if (!sessionStorage.getItem(draft)) sessionStorage.setItem(draft, said);
      }
      notice.background("fail", reason(e));
    } finally {
      hold(false);
    }
  }
  return (
    <form className="goComposer" onSubmit={(e) => { e.preventDefault(); void send(); }}>
      <textarea rows={1} value={text} onChange={(e) => write(e.target.value)} aria-label="Message"
        placeholder={running ? "Steer it" : "Reply"} enterKeyHint="enter" />
      <button className="round solid" title={stops ? "Stop" : "Send"} disabled={busy || (!stops && !text.trim())}>
        {stops ? <Square /> : <ArrowUp />}
      </button>
    </form>
  );
}

type Detail = DesktopRpc["detail"][1] & Page;
function ThreadView({ id, home, go, back, link }: { id: string; home?: Home; go: Go; back: () => void; link: Link }) {
  const read = useQuery<Detail>("detail", { thread: id, limit: PAGE });
  const data = read.data;
  const [grown, grow] = useState(0);
  const [reading, wait] = useState(false);
  const shown = useRef<Page>(undefined);
  const history = useMemo(() => (shown.current = data ? joined(shown.current, data) : shown.current), [data, grown]);
  const earlier = () => {
    const before = history!.messages[0].id;
    wait(true);
    call<Detail>("detail", { thread: id, limit: PAGE * 2, before }).then((older) => {
      // Joined once, here: a page read again later never brings it back.
      shown.current = extended(shown.current!, older, before);
      grow((n) => n + 1);
    }, fail).finally(() => wait(false));
  };
  const stream = useLive(id, (v) => v);
  const [pending, setPending] = useState<{ text: string; after: number }>();
  const [menu, setMenu] = useState(false);
  const [panel, open] = useState<Panel>();
  const row = home?.workbench.threads.find((t) => t.id === id);
  const questions = asked(home, id);
  const saidLast = (data?.messages ?? []).findLast((m) => m.role === "user")?.id ?? 0;
  useEffect(() => link.watch([id]), [id]);
  useEffect(() => { see(id); return () => see(id); }, [id, row?.last_at_ms]);
  useEffect(() => { if (pending && saidLast > pending.after) setPending(undefined); }, [saidLast]);
  const steps = stream?.finished ? undefined : stream?.steps;
  const messages = useMemo(() => [...(history?.messages ?? []), ...(steps ?? []),
    ...(pending ? [{ id: Number.MAX_SAFE_INTEGER, role: "user", body: pending.text, created_at: Date.now() }] : [])],
    [history, steps, pending]);
  const running = row?.status === "Working" || row?.status === "Waiting" || !!pending
    || data?.detail.turn_started_at_ms != null || !!(stream && !stream.finished && (stream.text || stream.steps?.length));
  const agents: Subagent[] = data?.detail.subagents ?? [];
  const stepped = !!data?.messages.some((m) => m.kind === "step");
  const turns = useQuery<{ id: number; files: Change[] }[]>(stepped ? "turnChanges" : "", { thread: id });
  const changed = useQuery<Change[]>(data && !data.host ? "changes" : "", { thread: id });
  const [add, del] = sum(changed.data ?? []);
  const fail = (e: unknown) => notice.background("fail", reason(e));
  const stopOne = (child: string) => void call("stopChild", { thread: id, id: child }).then(() => refreshThread(id), fail);
  const title = row?.title || agentTitle(home, id) || "Thread";
  return (
    <>
      <header className="goBar">
        <button className="round" title="Back" onClick={back}><ArrowLeft /></button>
        <span className="goHead"><b className="truncate">{title}</b>
          <small className="truncate">{[row?.workspace, row?.branch].filter(Boolean).join("  ")}</small></span>
        {!!changed.data?.length && <button className="diffPill" onClick={() => open({ tool: "Changes" })}
          aria-label={changed.data.length + " files changed"}><Count add={add} del={del} /></button>}
        <button className="round" title="Thread actions" onClick={() => setMenu(true)}><Ellipsis /></button>
      </header>
      <Away link={link} />
      <Follow.Provider value={(url) => void window.nova.openExternal(url)}>
        <div className="goThread">
          {!data && !read.error && <div className="hush"><Dots /> Opening the thread</div>}
          {read.error && !data && <p role="alert">{read.error}</p>}
          {history?.earlier && (
            <button className="more" disabled={reading} onClick={earlier}>{reading ? <Dots /> : "Show earlier messages"}</button>
          )}
          {data && <Transcript key={id} thread={id} messages={messages} position={read.position}
            live={stream?.text || ""} breaks={stream?.breaks} phases={stream?.phases} finished={stream?.finished}
            working={running && !questions.length} turns={turns.data} artifacts={data.artifacts as unknown as TurnArtifact[]} agents={agents} open={open}
            stopAgents={() => agents.filter((a) => a.running).forEach((a) => stopOne(a.id))} stopAgent={stopOne}
            stopTurn={() => void rpc("stop", { thread: id }).then(() => refreshThread(id), fail)} />}
        </div>
      </Follow.Provider>
      <div className="goFoot">
        {questions.map((q) => <Approval key={q.item.id} question={q} refresh={() => refreshThread(id)} />)}
        <Composer key={id} thread={id} seat={data?.detail.seat} running={running}
          sent={(text) => setPending(text ? { text, after: saidLast } : undefined)} />
      </div>
      {menu && <Actions row={row} id={id} agents={agents} go={go} back={back} close={() => setMenu(false)} />}
      {panel && <Shown panel={panel} thread={id} close={() => open(undefined)} />}
    </>
  );
}
const agentTitle = (home: Home | undefined, id: string) => {
  const q = asked(home, id)[0];
  return q?.item.title as string | undefined;
};

function Actions({ row, id, agents, go, back, close }: {
  row?: Thread; id: string; agents: Subagent[]; go: Go; back: () => void; close: () => void;
}) {
  const act = (action: DesktopRpc["action"][0]["action"], leave = false) => {
    close();
    rpc("action", { thread: id, action }).then(() => { refreshThread(id); if (leave) back(); },
      (e) => notice.background("fail", reason(e)));
  };
  return (
    <Sheet title={row?.title || "Thread"} close={close}>
      {agents.map((a) => (
        <button className="wide" key={a.id} onClick={() => { close(); go({ page: "thread", id: a.id }); }}>
          {a.running ? <Ring /> : a.failed ? <X /> : <CheckCircle />}<span className="truncate grow">{a.title}</span><ChevronRight />
        </button>
      ))}
      {row && <>
        <button className="wide" onClick={() => {
          const name = prompt("Rename the thread", row.title)?.trim();
          if (name && name !== row.title) act({ Rename: name });
        }}><span className="grow">Rename</span></button>
        <button className="wide" onClick={() => act(row.pinned ? "Unpin" : "Pin")}><Pin />{row.pinned ? "Unpin" : "Pin"}</button>
        <button className="wide" onClick={() => act(row.settled ? "Unsettle" : "Settle", !row.settled)}>
          <CheckCircle />{row.settled ? "Move back to threads" : "Settle"}</button>
        <button className="wide" onClick={() => act("Archive", true)}><Archive />Archive</button>
      </>}
    </Sheet>
  );
}

// What a turn made, read on the phone. A page is drawn with no scripts; a file of the project opens on the computer.
function Shown({ panel, thread, close }: { panel: Panel; thread: string; close: () => void }) {
  return (
    <Sheet title={panel.name || panel.tool} close={close}>
      {panel.html ? <iframe className="made" sandbox="" srcDoc={panel.html} title={panel.name} />
        : panel.markdown ? <article className="made"><Suspense fallback={<Dots />}><Reply text={panel.markdown} /></Suspense></article>
        : panel.source ? <pre className="made">{panel.source}</pre>
        : panel.tool === "Changes" ? <Changes thread={thread} start={panel.name} />
        : <p className="note">Open this one on the computer.</p>}
    </Sheet>
  );
}

function NewThread({ home, go, back }: { home?: Home; go: Go; back: () => void }) {
  const models = useQuery<DesktopRpc["models"][1]>("models");
  const [text, type] = useState(() => sessionStorage.getItem(slot("new")) ?? "");
  const [picked, pickProject] = useState(() => localStorage.getItem(slot("project")) ?? "");
  const [choice, pickModel] = useState<string>();
  const [effort, pickEffort] = useState<string>();
  const [worktree, isolate] = useState(false);
  const [busy, hold] = useState(false);
  const [bad, say] = useState("");
  const projects = home?.projects ?? [];
  const project = projects.find((p) => p.path === picked) ?? projects[0];
  const providers: Provider[] = (models.data?.providers ?? []).filter((p) =>
    models.data!.configured.includes(p.id) && p.models.length);
  const std = models.data?.defaults.default;
  const at = choice ?? (std ? std.provider + "/" + std.model : "");
  const all = providers.flatMap((p) => p.models.map((m) => ({ id: p.id + "/" + m.id, p, m })));
  const seat = all.find((m) => m.id === at) ?? all[0];
  const efforts = seat?.m.efforts ?? [];
  const level = effort && efforts.includes(effort) ? effort
    : [models.data?.defaults.efforts[seat?.id ?? ""], std?.effort, seat?.m.recommended].find((e) => e && efforts.includes(e)) ?? efforts[0] ?? "";
  async function start() {
    if (busy || !text.trim() || !project || !seat) return;
    hold(true);
    say("");
    try {
      const id = await rpc("send", { project: project.path, machine: "local", worktree, provider: seat.p.id, model: seat.m.id,
        effort: level, text: text.trim() });
      if (sessionStorage.getItem(slot("new")) === text) sessionStorage.removeItem(slot("new"));
      localStorage.setItem(slot("project"), project.path);
      queries.refresh(["home"]);
      go({ page: "thread", id: String(id) });
    } catch (e) {
      say(reason(e));
      hold(false);
    }
  }
  return (
    <>
      <header className="goBar">
        <button className="round" title="Back" onClick={back}><ArrowLeft /></button>
        <span className="goHead"><b>New thread</b></span>
      </header>
      <main className="goScroll fresh">
        <textarea autoFocus value={text} aria-label="What to do" placeholder="What should we build?"
          onChange={(e) => { type(e.target.value); sessionStorage.setItem(slot("new"), e.target.value); }} />
        <div className="picks">
          <label><small>Project</small>
            <select value={project?.path} onChange={(e) => pickProject(e.target.value)}>
              {projects.map((p) => <option key={p.path} value={p.path}>{p.name}</option>)}
            </select></label>
          <label><small>Model</small>
            <select value={seat?.id} onChange={(e) => pickModel(e.target.value)}>
              {providers.map((p) => {
                const names = modelLabels(p.models);
                return <optgroup key={p.id} label={p.name}>
                  {p.models.map((m) => <option key={m.id} value={p.id + "/" + m.id}>{names.get(m.id) ?? m.name}</option>)}
                </optgroup>;
              })}
            </select></label>
          {efforts.length > 1 && <label><small>Effort</small>
            <select value={level} onChange={(e) => pickEffort(e.target.value)}>
              {efforts.map((e) => <option key={e} value={e}>{effortLabel(e)}</option>)}
            </select></label>}
          <label><small>New worktree</small>
            <input type="checkbox" role="switch" checked={worktree} onChange={(e) => isolate(e.target.checked)} /></label>
        </div>
        {home && !projects.length && <p role="alert">Add a project on the computer first.</p>}
        {models.data && !seat && <p role="alert">No agent is signed in on the computer. Set one up there first.</p>}
        {(bad || models.error) && <p role="alert">{bad || models.error}</p>}
      </main>
      <div className="goFoot">
        <button className="sq solid start" disabled={busy || !text.trim() || !project || !seat} onClick={() => void start()}>
          {busy ? <><Dots /> Starting</> : "Start"}</button>
      </div>
    </>
  );
}

function Usage({ back }: { back: () => void }) {
  const usage = useQuery<UsageSnapshot>("usage");
  const sums = usage.data?.summary;
  return (
    <>
      <header className="goBar">
        <button className="round" title="Back" onClick={back}><ArrowLeft /></button>
        <span className="goHead"><b>Usage</b></span>
      </header>
      <main className="goScroll use">
        {!usage.data && !usage.error && <div className="hush"><Dots /> Reading usage</div>}
        {usage.error && <p role="alert">{usage.error}</p>}
        {sums && <div className="sums">
          {([["7 days", sums.d7], ["30 days", sums.d30], ["90 days", sums.d90]] as const).map(([name, d]) => (
            <div key={name}><small>{name}</small><b><Figure value={d.tokens} format={asTokens} /></b>
              <span>{d.usd == null ? "Unpriced" : <Figure value={d.usd} format={asUsd} />}</span></div>
          ))}
        </div>}
        {usage.data && <PlanBreakdown limits={usage.data.limits} />}
      </main>
    </>
  );
}

// The browser's history outlives a change of computer, and two computers can have the same thread number.
const here = (at: any): Place => at?.page && at.host === saved().current ? at : { page: "threads" };

function App({ link }: { link: Link }) {
  const state = useSyncExternalStore(link.subscribe, link.getState);
  const [place, set] = useState<Place>(() => here(history.state));
  const [computers, showComputers] = useState(false);
  const home = useQuery<Home>("home");
  const theme = useSyncExternalStore(onTheme, () => document.documentElement.dataset.theme as "light" | "dark");
  // The browser's own Back, and a swipe from the edge, walk the same places the buttons do.
  useEffect(() => {
    const moved = () => set(here(history.state));
    window.addEventListener("popstate", moved);
    return () => window.removeEventListener("popstate", moved);
  }, []);
  useEffect(() => { if (place.page !== "thread") link.watch([]); }, [place.page]);
  // On the home screen the icon counts what waits on the person, where the phone allows it.
  const waiting = new Set(home.data?.pending.map((q) => String(q.item.thread_id))).size;
  useEffect(() => {
    document.title = waiting ? "(" + waiting + ") Nova" : "Nova";
    if ("setAppBadge" in navigator) void navigator.setAppBadge(waiting).catch(() => {});
  }, [waiting]);
  const go: Go = (to) => {
    // A thread just started takes the place of the form that started it.
    if (place.page === "new" && to.page === "thread") history.replaceState({ ...to, host: saved().current, deep: history.state?.deep }, "");
    else history.pushState({ ...to, host: saved().current, deep: true }, "");
    set(to);
  };
  const back = () => {
    if (history.state?.deep) return history.back();
    history.replaceState(null, "");
    set({ page: "threads" });
  };
  const joined = state.at === "online" || !!home.data;
  if (state.at === "waiting") return (
    <main className="hello">
      <h1>{state.confirm ? "Connect to " + state.name + "?" : "Now press Allow on " + state.name + "."}</h1>
      <p>Check that {state.name} shows <b>{state.digits?.slice(0,3)} {state.digits?.slice(3)}</b>.</p>
      <p>This device can then follow and answer your threads there, and on the other computers on {state.name}'s list.</p>
      {state.confirm && <button className="sq solid" onClick={() => state.confirm?.()}>Digits match</button>}
      <button className="sq row" onClick={() => void link.cancel().then(() => location.reload())}>Cancel</button>
    </main>
  );
  if (state.at === "refused") return (
    <main className="hello"><Orb /><h1>Not connected</h1><p role="alert">{state.why}</p>
      <PasteCode />
      <div className="helloActs"><button className="sq row" onClick={() => location.reload()}>Try again</button>
        <button className="sq row" onClick={() => showComputers(true)}>Computers</button></div>
      {computers && <Computers close={() => showComputers(false)} />}
    </main>
  );
  if (!joined) return (
    <main className="hello"><Orb /><h1>{state.at === "away" && state.why ? "Your computer is away" : "Finding your computer"}</h1>
      <p>{state.at === "away" && state.why ? state.why : "Making an encrypted connection."}</p>
      {state.at === "away" && <div className="helloActs"><button className="sq row" onClick={() => void link.check()}>Try now</button>
        <button className="sq row" onClick={() => showComputers(true)}>Computers</button></div>}
      {computers && <Computers close={() => showComputers(false)} />}
    </main>
  );
  return (
    <div className="go" data-page={place.page}>
      {place.page === "thread" ? <ThreadView key={place.id} id={place.id} home={home.data} go={go} back={back} link={link} />
        : place.page === "new" ? <NewThread home={home.data} go={go} back={back} />
        : place.page === "usage" ? <Usage back={back} />
        : <Threads home={home.data} error={home.error} go={go} link={link} computers={() => showComputers(true)} />}
      {computers && <Computers close={() => showComputers(false)} />}
      <Toasts theme={theme} />
    </div>
  );
}
const onTheme = (fn: () => void) => {
  const seen = new MutationObserver(fn);
  seen.observe(document.documentElement, { attributeFilter: ["data-theme"] });
  return () => seen.disconnect();
};

export function mount(session: Session) {
  const link = session.link!;
  link.listen(({ topic, payload }) => {
    if (topic === "dropped") return;
    if (topic === "online") return queries.reconnected();
    queries.dispatch(topic, payload, requestAnimationFrame);
  });
  createRoot(document.getElementById("root")!).render(<App link={link} />);
}
