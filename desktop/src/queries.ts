import type { ConnectStatus, Data, SessionRow } from "./api";
import { endsStream, phaseOf, storedText, type Phase } from "./message_base";

type Listener = () => void;
export type Identity = { workspace?: string; session?: string };
export type Position = { id?: number; offset?: number };
type Snapshot = { data?: any; error?: string; position?: Position };
type Entry = {
  key: string;
  method: string;
  params: Data;
  snapshot?: Snapshot;
  listeners: Set<Listener>;
  generation: number;
  reading?: boolean;
  trailing?: boolean;
  timer?: ReturnType<typeof setTimeout>;
  delay?: number;
  bytes?: number;
  archived?: boolean;
};
// A live reply: its text, where a step or another phase split it (`breaks`), and the phase each part declared, by part.
export type Stream = { text: string; steps?: Data[]; breaks?: number[]; phases?: Phase[]; ended?: boolean; after?: number; finished?: boolean; author?: string };

// A text event's words joined to the live reply. A phase other than the part's own starts a part of its own; a mark with
// no words names the part it ends, and nothing when no words came since the last boundary.
function said(prior: Stream | undefined, event: Data) {
  const text = prior?.text ?? "";
  let { breaks, phases } = prior ?? {};
  const phase = phaseOf(event.phase);
  const mark = event.delta === "" && (phase !== undefined || event.phase === "end");
  if (prior?.ended && event.delta && text.length > (breaks?.at(-1) ?? 0))
    breaks = [...(breaks ?? []), text.length];
  if (phase && (!prior?.ended || event.delta)) {
    let at = breaks?.length ?? 0;
    const words = text.length > (breaks?.at(-1) ?? 0);
    if (event.delta && words && phases?.[at] && phases[at] !== phase) {
      breaks = [...(breaks ?? []), text.length];
      at++;
    }
    if (!phases?.[at] && (event.delta || words)) {
      phases = [...(phases ?? [])];
      phases[at] = phase;
    }
  }
  return { text: text + event.delta, ...(prior?.steps && { steps: prior.steps }), breaks, phases, ended: mark || (!event.delta && prior?.ended) };
}
const metadata = ["changes", "patch", "session.changes", "turnChanges", "read", "session.files.read"];
const answerKey = (thread: string, id: string) => JSON.stringify([thread, id]);
const threadState = ["home", "detail", "activity"];

// Status and messages are read separately. An idle thread can still have the preceding reply,
// even one with identical text. Only combine coding deltas after the most recent prompt.
function persisted(stream: Stream, messages: Data[] = []) {
  const parts: string[] = [];
  let reportsOnly = false;
  for (let i = messages.length - 1; i >= 0; --i) {
    const row = messages[i];
    if (row.role === "user") {
      if (stream.finished || stream.author == null) break;
      // A peer can post after a Pilot's report. Look past them only for the exact report.
      reportsOnly = true;
    }
    if (row.kind && row.kind !== "text") continue;
    // Rooms store a whole report before emitting its text. The terminal read can already
    // contain it. Coding deltas must still wait for their own terminal event.
    if (!stream.finished && row.role === "assistant" && (!row.author || row.author === stream.author)
      && row.body === stream.text) return true;
    if (reportsOnly) continue;
    if (stream.after != null && row.id <= stream.after) break;
    parts.push(storedText(row));
  }
  return (stream.finished || stream.author != null) && parts.length > 0 && parts.reverse().join("").endsWith(stream.text);
}

// A turn that is running and has said nothing since the last prompt cannot own a finished stream: it is the reply of
// the turn before, which a steer stopped (steering starts the next turn at once, so the thread is never idle).
function staleAfterSteer(stream: Stream, running: boolean, messages: Data[] = []) {
  if (!stream.finished || !running) return false;
  for (let i = messages.length - 1; i >= 0; --i) {
    const row = messages[i];
    if (row.role === "user") return true;
    if (!row.kind || row.kind === "text") return false;
  }
  return false;
}

// A renderer has one bridge. Handles are cheap to make during render. Only subscribing creates a read or
// promotes a cached detail, so an abandoned React render cannot hold a thread or change eviction order.
export class QueryStore {
  private entries = new Map<string, Entry>();
  private recent = new Set<Entry>();
  private bytes = 0;
  private streams = new Map<string, Stream>();
  private listeners = new Map<string, Set<Listener>>();
  private pending = new Map<string, Stream>();
  private frame = false;
  private stepCalls = new Map<string, Set<string>>();
  private turns = new Map<string, symbol>();
  private authors = new Map<string, string>();
  private offline = false;
  private account?: string | false;
  private session = new AbortController();
  private sessionListeners = new Set<Listener>();

  private answers = new Map<string, { busy: boolean; error: string }>();
  private answerListeners = new Set<Listener>();

  // Control and Review can mount independently while the same question is still on Home.
  answer(thread: string, id: string) {
    const key = answerKey(thread, id), session = this.answers;
    const publish = () => this.answerListeners.forEach((fn) => fn());
    return {
      getSnapshot: () => this.answers.get(key),
      subscribe: (fn: Listener) => {
        this.answerListeners.add(fn);
        return () => { this.answerListeners.delete(fn); };
      },
      begin: () => {
        if (session !== this.answers || session.get(key)?.busy) return;
        const attempt = { busy: true, error: "" };
        session.set(key, attempt);
        publish();
        const current = () => session === this.answers && session.get(key) === attempt;
        return {
          current,
          reject: (error: string) => {
            if (!current()) return;
            session.set(key, { busy: false, error });
            publish();
          },
        };
      },
    };
  }

  get submissionSession() {
    return this.session.signal;
  }

  onSessionReset(fn: Listener) {
    this.sessionListeners.add(fn);
    return () => { this.sessionListeners.delete(fn); };
  }

  cancelSubmissions() {
    this.session.abort();
    this.session = new AbortController();
  }

  get speakers() {
    return Object.fromEntries(this.authors);
  }

  get paused() {
    return this.offline || this.account === false;
  }

  observeConnectStatus(status: ConnectStatus) {
    // Connect is optional. A local profile's initial status is not a sign-out.
    if (status.signed_in || this.account !== undefined) this.dispatch("connect://status", status);
  }

  constructor(
    private call: (method: string, params: Data) => Promise<any>,
    private maxBytes = 6 * 1024 * 1024,
    private maxThreads = 12,
  ) {}

  query(method: string, params: Data = {}, identity?: Identity) {
    const key = JSON.stringify([method, params, identity?.workspace, identity?.session]);
    const getSnapshot = () => this.entries.get(key)?.snapshot;
    const subscribe = (fn: Listener) => {
      if (!method) return () => {};
      let entry = this.entries.get(key);
      if (!entry) {
        entry = { key, method, params, listeners: new Set(), generation: 0 };
        this.entries.set(key, entry);
      }
      this.removeRecent(entry);
      if (!entry.listeners.size) entry.archived = false;
      entry.listeners.add(fn);
      if (entry.listeners.size === 1 && !entry.reading) this.invalidate(entry);
      return () => {
        entry.listeners.delete(fn);
        if (entry.listeners.size) return;
        clearTimeout(entry.timer);
        entry.timer = undefined;
        // Only inactive details count against the cache. Measure the whole payload, including artifacts
        // and members, once on departure rather than once per streaming update.
        if (method === "detail" && entry.snapshot?.data && !entry.archived && !this.paused) {
          const bytes = new TextEncoder().encode(JSON.stringify(entry.snapshot.data)).byteLength;
          if (bytes <= this.maxBytes) {
            this.recent.add(entry);
            entry.bytes = bytes;
            this.bytes += bytes;
            while (this.recent.size > this.maxThreads || this.bytes > this.maxBytes)
              this.drop(this.recent.values().next().value!);
            return;
          }
        }
        this.drop(entry);
      };
    };
    return { key, getSnapshot, subscribe, refresh: () => {
      const entry = this.entries.get(key);
      if (entry) this.invalidate(entry);
    } };
  }

  private removeRecent(entry: Entry) {
    if (this.recent.delete(entry)) this.bytes -= entry.bytes!;
  }

  private drop(entry: Entry) {
    this.removeRecent(entry);
    if (entry.method === "detail") this.authors.delete(entry.params.thread);
    clearTimeout(entry.timer);
    entry.timer = undefined;
    entry.trailing = false;
    ++entry.generation;
    entry.snapshot = undefined;
    if (!entry.reading && !entry.listeners.size) this.entries.delete(entry.key);
  }

  // A detached read still owns its flight. Reopening the same key joins it.
  private async read(entry: Entry) {
    entry.reading = true;
    entry.trailing = false;
    const generation = entry.generation;
    const { method, params } = entry;
    let result: Snapshot;
    try {
      result = { data: await this.call(method, params) };
    } catch (err) {
      result = { error: String(err).split("Error: ").at(-1) };
    }
    entry.reading = false;
    if (!entry.listeners.size) {
      if (!this.recent.has(entry)) this.entries.delete(entry.key);
      return;
    }
    if (generation !== entry.generation) {
      if (!entry.timer) this.invalidate(entry);
      return;
    }
    const previous = entry.snapshot;
    // A failed Home read says nothing about whether a question is still open.
    // Keep the mounted form and its inputs until a fresh list replaces it.
    if (method === "home" && result.error && previous?.data?.pending?.length) result.data = previous.data;
    entry.snapshot = result;
    if (method === "home" && !result.error && this.answers.size && Array.isArray(result.data?.pending)) {
      const open = new Set(result.data.pending.map(({ item }: Data) => answerKey(String(item.thread_id), item.id)));
      for (const key of this.answers.keys()) if (!open.has(key)) this.answers.delete(key);
      this.answerListeners.forEach((fn) => fn());
    }
    if (method === "detail") {
      result.position = previous?.position ?? {};
      const id = params.thread, detail = result.data?.detail;
      if (result.error) result.data = previous?.data;
      // A room sends done before its report text, which may still be waiting for a frame.
      const stream = this.pending.get(id) ?? this.streams.get(id);
      if (detail?.thread_id === id && detail.turn_started_at_ms == null && stream
        && ((stream.finished && !stream.text && stream.steps) || persisted(stream, result.data.messages))) {
        this.pending.delete(id);
        this.turns.delete(id);
        this.publish(id);
      } else if (detail?.thread_id === id && stream
        && staleAfterSteer(stream, detail.turn_started_at_ms != null, result.data.messages)) {
        this.pending.delete(id);
        this.publish(id);
      }
    }
    entry.listeners.forEach((fn) => fn());
    if (entry.trailing) this.invalidate(entry);
    // A new link can appear online just before it can answer. Retry only the initial
    // project listing, once. Unsubscribing or an explicit refresh cancels the timer.
    else if (!previous && result.error && method === "env_call" && params.command === "projects_list")
      this.invalidate(entry, 800);
  }

  private invalidate(entry: Entry, delay = 0) {
    if (entry.archived || (this.paused && entry.method === "detail") || (this.offline && entry.method === "home")) return;
    if (!entry.listeners.size) {
      if (entry.reading) ++entry.generation;
      return;
    }
    if (delay && (entry.trailing || (entry.timer && entry.delay! <= delay))) return;
    // Home includes approvals. Background writes queue a follow-up without invalidating the
    // pending answer. A later timer must never postpone an already queued urgent read.
    if (entry.method !== "home" || !delay) ++entry.generation;
    clearTimeout(entry.timer);
    entry.delay = delay;
    const run = () => {
      entry.timer = undefined;
      if (entry.reading) entry.trailing = true;
      else void this.read(entry);
    };
    if (delay) entry.timer = setTimeout(run, delay);
    else run();
  }

  refresh(methods?: string[], id?: string, delay = 0) {
    for (const entry of this.entries.values()) {
      if (methods && !methods.includes(entry.method)) continue;
      const thread = entry.params.thread ?? entry.params.thread_id;
      if (id && thread != null && String(thread) !== id) continue;
      this.invalidate(entry, delay);
    }
  }

  /** The link is back. Words of a streamed reply were missed, so what is stored replaces it. A read that waited
      through the gap answers by itself, so only the others are asked again. */
  reconnected() {
    this.pending.clear();
    this.turns.clear();
    this.stepCalls.clear();
    for (const id of [...this.streams.keys()]) this.publish(id);
    for (const entry of this.entries.values()) if (!entry.reading) this.invalidate(entry);
  }

  forget(id?: string, active = false) {
    if (id) {
      this.pending.delete(id);
      this.turns.delete(id);
      this.publish(id);
      this.authors.delete(id);
      this.stepCalls.delete(id);
    } else {
      this.authors.clear();
      if (active) {
        this.pending.clear();
        this.turns.clear();
        this.stepCalls.clear();
        this.streams.forEach((_, key) => this.publish(key));
      }
    }
    for (const entry of this.entries.values()) {
      if (entry.method !== "detail" || (id && entry.params.thread !== id)) continue;
      if (!id && !active && entry.listeners.size) continue;
      this.drop(entry);
      if (entry.listeners.size) {
        if (id) entry.archived = true;
        entry.listeners.forEach((fn) => fn());
        if (!id) this.invalidate(entry);
      }
    }
  }

  live(id: string) {
    return {
      getSnapshot: () => this.streams.get(id),
      subscribe: (fn: Listener) => {
        const listeners = this.listeners.get(id) ?? new Set();
        this.listeners.set(id, listeners);
        listeners.add(fn);
        return () => {
          listeners.delete(fn);
          if (!listeners.size) {
            this.listeners.delete(id);
            if (this.streams.get(id)?.finished) this.streams.delete(id);
          }
        };
      },
    };
  }

  private publish(id: string, stream?: Stream) {
    if (stream) this.streams.set(id, stream);
    else this.streams.delete(id);
    this.listeners.get(id)?.forEach((fn) => fn());
  }

  flush() {
    this.frame = false;
    this.pending.forEach((stream, id) => this.publish(id, stream));
    this.pending.clear();
  }

  // Stop can be requested before the first text, and can return after the next turn starts.
  turn(id: string) {
    if (!this.turns.has(id)) this.turns.set(id, Symbol());
    return this.turns.get(id)!;
  }

  finish(id: string, turn?: symbol) {
    if (turn && turn !== this.turns.get(id)) return false;
    this.turns.delete(id);
    this.stepCalls.delete(id);
    const stream = this.pending.get(id) ?? this.streams.get(id);
    this.pending.delete(id);
    if (stream) this.publish(id, this.listeners.has(id) ? { ...stream, finished: true } : undefined);
    this.refresh(threadState, id);
    return true;
  }

  private lastIdleMessage(id: string): number | undefined {
    for (const entry of this.entries.values()) {
      if (entry.method !== "detail" || entry.params.thread !== id || !entry.listeners.size) continue;
      const data = entry.snapshot?.data;
      if (data?.detail?.turn_started_at_ms == null) return data?.messages?.at(-1)?.id;
    }
  }

  private openLeads(id: string) {
    return Array.from(this.entries.values()).filter(entry => entry.method === "detail" && entry.listeners.size &&
      entry.snapshot?.data?.detail?.subagents?.some((child: Data) => child.id === id));
  }

  dispatch(topic: string, payload: Data = {}, schedule?: (flush: () => void) => void) {
    const id = payload?.thread_id == null ? undefined : String(payload.thread_id);
    const event = payload?.event;
    // How much a running command printed changes nothing shown here.
    if (event?.type === "output") return;
    // Only an open swarm holds a sessions query. Coalesce sibling updates without subscribing to their transcripts.
    if (id && topic.startsWith("thread://") && event?.type !== "text" && event?.type !== "thinking") {
      for (const entry of this.entries.values()) {
        if (entry.method !== "thread_sessions" || !entry.listeners.size) continue;
        const lead = String(entry.params.thread_id);
        if (lead === id) this.invalidate(entry, 100);
        else if (lead === String(payload.parent) || entry.snapshot?.data?.some((row: SessionRow) => String(row.id) === id))
          this.refresh(["detail", "thread_sessions"], lead, 100);
      }
    }
    if (topic === "thread://event" && id) {
      if (event?.type === "text") {
        if (this.paused) return;
        if (payload.author && this.authors.get(id) !== payload.author) {
          // Background speakers can be needed for a notification without ever opening a detail.
          this.authors.delete(id);
          this.authors.set(id, payload.author);
          if (this.authors.size > this.maxThreads) this.authors.delete(this.authors.keys().next().value!);
        }
        const prior = this.pending.get(id) ?? this.streams.get(id);
        if (prior?.finished) this.turns.delete(id);
        const after = prior && !prior.finished ? prior.after : this.lastIdleMessage(id);
        this.pending.set(id, { after, author: payload.author, ...said(prior?.finished ? undefined : prior, event) });
        if (schedule && !this.frame) {
          this.frame = true;
          schedule(() => this.flush());
        }
        return;
      }
      // Like mergeSteps, keep a tool's completion with its start even if text came between them.
      let newStep = event?.type === "step";
      if (newStep && event.id && !this.paused) {
        const seen = this.stepCalls.get(id) ?? new Set<string>();
        newStep = !seen.has(event.id);
        seen.add(event.id);
        this.stepCalls.set(id, seen);
      }
      // The tool event can beat its stored row by several frames. Keep the boundary even if both
      // text chunks arrive in the same frame. Repeated updates of one step share a boundary.
      if (newStep || event?.type === "widget" || event?.type === "thinking") {
        const prior = this.pending.get(id) ?? this.streams.get(id);
        if (prior?.text && !prior.finished && prior.breaks?.at(-1) !== prior.text.length) {
          const next = { ...prior, breaks: [...(prior.breaks ?? []), prior.text.length] };
          if (this.pending.has(id)) this.pending.set(id, next);
          else this.publish(id, next);
        }
      }
      // A watched command arrives before its synced message. Update the same row in place on completion.
      if (payload.watched && event?.type === "step" && !this.paused) {
        const prior = this.pending.get(id) ?? this.streams.get(id);
        const live = prior?.finished ? undefined : prior;
        const steps = [...(live?.steps ?? [])];
        const at = event.id ? steps.findIndex(s => s.call === event.id) : -1;
        const row = { id: -1 - steps.length, created_at: Date.now(), role: "assistant", kind: "step",
          call: event.id, body: JSON.stringify(event) };
        if (at < 0) steps.push(row);
        else steps[at] = { ...steps[at], body: row.body };
        const next = { text: "", ...live, steps };
        this.pending.delete(id);
        this.publish(id, next);
        return;
      }
      if (endsStream(event)) {
        this.finish(id);
        return id;
      }
      // A resolution is authoritative even if the next Home read fails. Leave other forms mounted.
      if (event?.type === "approval_resolved" && typeof event.id === "string") {
        for (const entry of this.entries.values()) {
          if (entry.method !== "home") continue;
          const data = entry.snapshot?.data;
          if (!data?.pending?.length) continue;
          const pending = data.pending.filter(({ item }: Data) =>
            String(item.thread_id) !== id || item.id !== event.id);
          if (pending.length === data.pending.length) continue;
          entry.snapshot = { ...entry.snapshot, data: { ...data, pending } };
          entry.listeners.forEach((fn) => fn());
        }
      }
      if (event?.type === "approval" || event?.type === "approval_resolved") return this.refresh(threadState, id);
      if (event?.type === "step" || event?.type === "artifact" || event?.type === "widget")
        return this.refresh(["detail", "artifacts", ...metadata], id, 100);
      return this.refresh(["detail"], id, 100);
    }
    // The bridge does not distinguish streamed writes from structural ones. Sample while a reply
    // streams, but keep a bounded wait for standalone writes. Approval and end events bypass both.
    if (topic === "thread://messages" && id) {
      const stream = this.pending.get(id) ?? this.streams.get(id);
      return this.refresh(threadState, id, stream && !stream.finished ? 1000 : 100);
    }
    const account = topic === "account://changed" || topic === "connect://status";
    const person = account && typeof payload?.signed_in === "boolean"
      ? payload.signed_in ? payload.person?.id ?? (this.account || "") : false
      : this.account;
    const changed = person !== this.account;
    if (topic === "offline" || changed) {
      // The first status describes the current session. A later switch can reuse its thread ids.
      const reset = topic !== "connect://status" || this.account !== undefined || !payload.signed_in;
      if (topic === "offline") this.offline = true;
      this.account = person;
      // A late read must not restore permissions from a previous session.
      if (reset) {
        this.cancelSubmissions();
        this.sessionListeners.forEach(fn => fn());
        this.answers = new Map();
        this.answerListeners.forEach((fn) => fn());
        for (const entry of this.entries.values()) {
          if (entry.method !== "home") continue;
          this.drop(entry);
          entry.listeners.forEach((fn) => fn());
          this.invalidate(entry);
        }
      }
      // Advance every detail generation, including detached reads, on either side of sign-in.
      this.forget(undefined, true);
      if (topic === "offline") return;
    }
    if (changed || topic === "account://changed" || topic === "accounts://changed")
      this.refresh(["usage"], undefined, 100);
    if (topic === "threads://synced" || topic === "online") {
      if (topic === "online") this.offline = false;
      this.forget();
      return this.refresh(topic === "online" ? undefined : [...threadState, "archived_threads"]);
    }
    if (topic === "thread://archived" || topic === "thread://deleted") {
      if (id && topic === "thread://archived" && payload.archived === false) {
        for (const entry of this.entries.values()) {
          if (!entry.archived || entry.params.thread !== id) continue;
          entry.archived = false;
          this.invalidate(entry);
        }
      } else if (id && topic === "thread://archived" && (payload.source === "sweep" || payload.source === "mcp")
        && this.openLeads(id).length) {
        // The lead and idle sweep can archive a worker while its inspector is still reading it.
        this.refresh(["detail"], id);
      } else if (id) this.forget(id);
      // Deletion cascades to descendants whose IDs can be reused. The event only names the root.
      if (topic === "thread://deleted") {
        this.cancelSubmissions();
        this.forget(undefined, true);
      }
      return this.refresh(["home", "archived_threads"]);
    }
    if (topic === "thread://report" || topic === "thread://settlement" || topic === "thread://done") {
      // Settlement precedes the report that names the parent. An open lead already lists its children.
      if (id) for (const lead of this.openLeads(id))
        this.refresh(["detail", ...metadata], lead.params.thread, 100);
      if (payload?.parent != null) this.refresh(["detail", ...metadata], String(payload.parent), 100);
    }
    if (topic === "thread://settlement" || topic === "thread://done" || topic === "thread://worktree")
      return this.refresh([...threadState, "usage", "branch", ...metadata], id, 100);
    if (topic === "thread://renamed") this.refresh(["artifacts"], id, 100);
    if (topic === "thread://renamed" || topic === "thread://pinned" || topic === "thread://unread")
      return this.refresh(["home", "archived_threads"], id, 100);
    if (topic === "threads://live") return this.refresh(["home", "detail"], undefined, 100);
    // A linked computer's question came, was answered or went away: Home's approvals read again at once.
    if (topic === "peers://device_question") this.refresh(["home"]);
    const area = areaOf(topic);
    if (area === "threads") {
      if (payload?.parent != null) this.refresh(["detail"], String(payload.parent), 100);
      return this.refresh(threadState, id, 100);
    }
    if (area === "pilots" || area === "routines") this.refresh(["home", "activity"], undefined, 100);
    if (area === "inbox") this.refresh(["home"]);
    if (area === "chats" && !topic.startsWith("peer://stream") && topic !== "peer://presence")
      this.refresh(["home", "detail"], id ?? payload?.chat_id?.match?.(/^n(\d+)$/)?.[1], 100);
    if (area) {
      for (const entry of this.entries.values()) {
        if (refreshArea[entry.method] !== area) continue;
        if (entry.method === "access" && payload?.provider && entry.params.provider !== payload.provider) continue;
        this.invalidate(entry, 100);
      }
    }
  }
}

export function areaOf(topic: string) {
  if (topic.startsWith("usage://")) return "usage";
  if (
    topic.startsWith("account://") ||
    topic.startsWith("accounts://") ||
    topic.startsWith("providers://") ||
    topic.startsWith("oauth://")
  )
    return "providers";
  if (
    topic.startsWith("cli://") ||
    topic.startsWith("clis://") ||
    topic.startsWith("update://")
  )
    return "updates";
  if (topic.startsWith("settings://")) return "settings";
  if (topic.startsWith("memory://") || topic.startsWith("teammates://memory"))
    return "memory";
  if (topic.startsWith("connectors://")) return "tools";
  if (topic.startsWith("routines://") || topic.startsWith("automation://"))
    return "routines";
  if (
    topic.startsWith("pilots://") ||
    topic.startsWith("teammates://") ||
    topic.startsWith("bots://")
  )
    return "pilots";
  if (
    topic.startsWith("devices://") ||
    topic.startsWith("peers://") ||
    topic.startsWith("computer://")
  )
    return "devices";
  if (topic.startsWith("peer://") || topic.startsWith("chats://"))
    return "chats";
  if (
    topic.startsWith("control://") ||
    topic.startsWith("factory://") ||
    topic.startsWith("sandboxes://")
  )
    return "control";
  if (topic.startsWith("blobs://") || topic.startsWith("room://"))
    return "artifacts";
  if (topic.startsWith("waiting://") || topic.startsWith("notifications://"))
    return "inbox";
  if (
    topic.startsWith("thread://") ||
    topic.startsWith("threads://") ||
    topic.startsWith("queue://") ||
    topic.startsWith("goal://") ||
    topic.startsWith("leave://")
  )
    return "threads";
  return undefined;
}
export type EventArea = NonNullable<ReturnType<typeof areaOf>>;
const refreshArea: Record<string, EventArea | undefined> = {
  settings: "settings",
  memory: "memory",
  audit: "inbox",
  chat_members: "chats",
  chat_invites: "chats",
  skills: "control",
  plugins: "tools",
  tools: "tools",
  artifacts: "artifacts",
  routines: "routines",
  models: "providers",
  access: "providers",
  usage: "usage",
  machines: "devices",
  control_list: "control",
  devices_list: "devices",
  remote_jobs: "devices",
  provider_status: "providers",
  routine_approvals: "routines",
  teammate_memory_list: "memory",
  asks: "inbox",
};
