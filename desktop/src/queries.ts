import type { Data } from "./api";
import { endsStream } from "./message_base";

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
  timer?: ReturnType<typeof setTimeout>;
  delay?: number;
  bytes?: number;
  suspended?: "archived" | "offline";
};
type Stream = { text: string; finished?: boolean };
const metadata = ["changes", "session.changes", "turnChanges", "read", "session.files.read"];
const threadState = ["home", "detail", "activity"];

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
  private turns = new Map<string, symbol>();
  speakers: Record<string, string> = {};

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
      if (!entry.listeners.size) entry.suspended = undefined;
      entry.listeners.add(fn);
      if (entry.listeners.size === 1 && !entry.reading) this.invalidate(entry);
      return () => {
        entry.listeners.delete(fn);
        if (entry.listeners.size) return;
        clearTimeout(entry.timer);
        entry.timer = undefined;
        // Only inactive details count against the cache. Measure the whole payload, including artifacts
        // and members, once on departure rather than once per streaming update.
        if (method === "detail" && entry.snapshot?.data && !entry.suspended) {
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
    ++entry.generation;
    entry.snapshot = undefined;
    if (!entry.reading) this.entries.delete(entry.key);
  }

  // A detached read still owns its flight. Reopening the same key joins it. An invalidation during
  // that flight rejects both stale data and stale errors and requests just one follow-up.
  private async read(entry: Entry) {
    entry.reading = true;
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
      if (!entry.timer && !entry.suspended) void this.read(entry);
      return;
    }
    const previous = entry.snapshot;
    entry.snapshot = result;
    if (method === "detail") {
      result.position = previous?.position ?? {};
      const id = params.thread, detail = result.data?.detail;
      if (result.error) result.data = previous?.data;
      if (detail?.thread_id === id && detail.turn_started_at_ms == null && this.streams.get(id)?.finished)
        this.publish(id);
    }
    entry.listeners.forEach((fn) => fn());
  }

  private invalidate(entry: Entry, delay = 0) {
    if (entry.suspended) return;
    if (!entry.listeners.size) {
      if (entry.reading) ++entry.generation;
      return;
    }
    if (entry.timer && delay && entry.delay! <= delay) return;
    ++entry.generation;
    clearTimeout(entry.timer);
    entry.delay = delay;
    const run = () => {
      entry.timer = undefined;
      if (!entry.reading) void this.read(entry);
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

  forget(id?: string, active = false) {
    if (id) {
      this.pending.delete(id);
      this.turns.delete(id);
      this.publish(id);
      delete this.speakers[id];
    }
    for (const entry of this.entries.values()) {
      if (entry.method !== "detail" || (id && entry.params.thread !== id)) continue;
      if (entry.listeners.size) {
        if (!id && !active) continue;
        entry.suspended = id ? "archived" : "offline";
        clearTimeout(entry.timer);
        entry.timer = undefined;
        ++entry.generation;
        entry.snapshot = undefined;
        entry.listeners.forEach((fn) => fn());
      } else this.drop(entry);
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
    const stream = this.pending.get(id) ?? this.streams.get(id);
    this.pending.delete(id);
    if (stream) this.publish(id, this.listeners.has(id) ? { ...stream, finished: true } : undefined);
    this.refresh(threadState, id);
    return true;
  }

  dispatch(topic: string, payload: Data = {}, schedule?: (flush: () => void) => void) {
    const id = payload?.thread_id == null ? undefined : String(payload.thread_id);
    const event = payload?.event;
    if (topic === "thread://event" && id) {
      if (event?.type === "text") {
        if (payload.author) this.speakers[id] = payload.author;
        const prior = this.pending.get(id) ?? this.streams.get(id);
        if (prior?.finished) this.turns.delete(id);
        this.pending.set(id, { text: (prior?.finished ? "" : prior?.text ?? "") + event.delta });
        if (schedule && !this.frame) {
          this.frame = true;
          schedule(() => this.flush());
        }
        return;
      }
      if (endsStream(event)) {
        this.finish(id);
        return id;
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
    if (topic === "offline" || (account && payload?.signed_in === false)) {
      this.forget(undefined, true);
      this.pending.clear();
      this.turns.clear();
      this.streams.forEach((_, key) => this.publish(key));
      this.speakers = {};
      if (topic === "offline") return;
    }
    const restored = topic === "thread://archived" && payload.archived === false;
    if (topic === "online" || account || restored) {
      for (const entry of this.entries.values()) {
        if (entry.suspended === (restored ? "archived" : "offline") && (!id || entry.params.thread === id)) {
          entry.suspended = undefined;
          if (topic !== "online") this.invalidate(entry);
        }
      }
    }
    if (topic === "threads://synced" || topic === "online") {
      this.forget();
      return this.refresh(topic === "online" ? undefined : [...threadState, "archived_threads"]);
    }
    if (topic === "thread://archived" || topic === "thread://deleted") {
      if (id && !restored) this.forget(id);
      return this.refresh(["home", "archived_threads"]);
    }
    if (topic === "thread://settlement" || topic === "thread://done" || topic === "thread://worktree")
      return this.refresh([...threadState, "usage", "branch", ...metadata], id, 100);
    if (topic === "thread://renamed" || topic === "thread://pinned" || topic === "thread://unread")
      return this.refresh(["home", "archived_threads"], id, 100);
    if (topic === "threads://live") return this.refresh(["home", "detail"], undefined, 100);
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
