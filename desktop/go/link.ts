// One computer's connection, as the `window.nova` the app's own code calls. In plain words: a phone loses its link all
// the time (a locked screen, a lift, a change of network), so a read waits for the next connection and asks again, while
// anything that changes a thread fails at once and says so. It is never sent twice.
import type { Data, Home } from "../src/api";

/** One open connection (crates/seq-remote/src/web.rs `Remote`). */
export type Wire = {
  welcome: string;
  digits?: string;
  finish?(): Promise<string>;
  send(text: string): Promise<void>;
  next(): Promise<string | undefined>;
  close(): Promise<void>;
  /** End a link its person cancelled: a computer that already allowed it forgets this device. */
  cancel?(): Promise<void>;
};
export type LinkState = { confirm?: () => void; digits?: string; at: "connecting" | "waiting" | "online" | "away" | "refused"; why?: string; name?: string };

type ConnectionIssue = { kind: "offline" | "relay" | "paste" } | { kind: "silent"; name: string; time: string };
export function connectionMessage(issue: ConnectionIssue) {
  switch (issue.kind) {
    case "offline": return "This phone is offline.";
    case "relay": return "The relay between your devices cannot be reached.";
    case "paste": return "Paste the link from the computer instead.";
    case "silent": return issue.name + " has not answered since " + issue.time + ". It may be asleep.";
  }
}

const WRITES = new Set(["action", "answer", "send", "stop", "stopChild"]);
// A relay carries about 120 KB a second, so the two large reads run at most once in this long however often they are due.
const HEAVY = new Set(["detail", "home"]);
const GAP = 1000;
const BACKOFF = [0, 1000, 2000, 5000, 10_000, 20_000];
const WAKE = 4000;
export const DROPPED = "The connection dropped. Check the thread before you send it again.";
export const AWAY = "Your computer is not connected right now. Try again in a moment.";

type Call = { id: number; method: string; params: Data; ok: (v: any) => void; no: (e: Error) => void };
const said = (e: unknown) => String((e as Error)?.message ?? e);
const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

export type SharedHome = { host: string; name: string; home: Home };
export function mergedHomes(local: Home, others: SharedHome[]) {
  const owners = new Map<string, { host: string; name: string; id: string }>();
  const threads = local.workbench.threads.filter(t => !t.copy);
  const pending = [...local.pending];
  for (const { host, name, home } of others) {
    for (const t of home.workbench.threads) {
      if (t.copy) continue;
      const id = host + ":" + t.id;
      owners.set(id, { host, name, id: t.id });
      threads.push({ ...t, id, workspace: [name, t.workspace].filter(Boolean).join(" / ") });
    }
    for (const q of home.pending) {
      pending.push({ ...q, item: { ...q.item, thread_id: host + ":" + q.item.thread_id } });
    }
  }
  return { home: { ...local, pending, workbench: { ...local.workbench, threads } }, owners };
}

export class Link {
  others: { host: string; name: string; open: () => Link }[] = [];
  state: LinkState = { at: "connecting" };
  private wire?: Wire;
  /** Ends the wait on the open connection, whether or not its own read ever returns. */
  private over?: () => void;
  private ids = 0;
  private calls = new Map<number, Call>();
  private sending: Promise<void> = Promise.resolve();
  private listeners = new Set<(msg: Data) => void>();
  private watchers = new Set<() => void>();
  private last = new Map<string, number>();
  private open: string[] = [];
  private tries = 0;
  private heard?: Date;
  private wake?: () => void;
  private ended = false;

  constructor(private dial: () => Promise<Wire>, private accepted?: (welcome: any) => void, private confirmPair = false) {}

  subscribe = (fn: () => void) => {
    this.watchers.add(fn);
    return () => void this.watchers.delete(fn);
  };
  getState = () => this.state;
  listen = (fn: (msg: Data) => void) => {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  };
  private set(state: LinkState) {
    this.state = { name: this.state.name, ...state };
    this.watchers.forEach((fn) => fn());
  }

  private away(why?: string) {
    if (globalThis.navigator?.onLine === false) return connectionMessage({kind:"offline"});
    if (why === "relay unavailable") return connectionMessage({kind:"relay"});
    if (!this.heard || !this.state.name) return why;
    return connectionMessage({kind:"silent", name:this.state.name, time:this.heard.toLocaleTimeString([], {hour:"numeric",minute:"2-digit"})});
  }

  /** Connect, and connect again whenever the link drops, until the computer refuses this device. */
  async run() {
    while (!this.ended) {
      let wire: Wire | undefined;
      let welcome;
      try {
        wire = await this.dial();
        welcome = JSON.parse(wire.welcome);
        if (welcome.waiting) {
          if (!wire.digits || !wire.finish) throw Error("refused: Update Nova here.");
          this.wire = wire;
          const waiting = { at: "waiting", name: String(welcome.host).slice(0,40), digits: wire.digits } as const;
          if (this.confirmPair) {
            await new Promise<void>(confirm => this.set({ ...waiting, confirm }));
            if (this.ended) return;
            this.confirmPair = false;
          }
          this.set(waiting);
          welcome = JSON.parse(await wire.finish());
          this.wire = undefined;
        }
        if (!this.ended) this.accepted?.(welcome);
      } catch (e) {
        this.wire = undefined;
        void wire?.close().catch(() => {});
        if (this.ended) return;
        const why = said(e);
        // A full computer has room again when another phone leaves: that is a wait, never an answer.
        if (why.startsWith("refused: ") && !why.startsWith("refused: Too many phones")) {
          this.set({ at: "refused", why: why.slice(9) });
          return this.fail(why.slice(9));
        }
        this.set({ at: "away", why: this.away(why) });
        await this.rest();
        continue;
      }
      if (this.ended) return void wire.close().catch(() => {});
      this.tries = 0;
      // Only what waited through the drop is asked again: a screen that hears "online" asks for itself.
      const waited = [...this.calls.values()];
      const over = new Promise<void>((done) => (this.over = done));
      this.wire = wire;
      this.sending = Promise.resolve();
      this.heard = new Date();
      this.set({ at: "online", name: welcome.host });
      if (this.open.length) void this.call("watch_threads", { threads: this.open }).catch(() => {});
      waited.forEach((c) => this.put(c));
      this.tell({ topic: "online" });
      await Promise.race([this.read(wire), over]);
      this.drop(wire);
      await this.rest();
    }
  }

  private async rest() {
    const ms = BACKOFF[Math.min(this.tries++, BACKOFF.length - 1)];
    await Promise.race([wait(ms), new Promise<void>((now) => (this.wake = now))]);
    this.wake = undefined;
  }

  private async read(wire: Wire) {
    try {
      for (let text; (text = await wire.next()) !== undefined; ) {
        if (this.wire !== wire) return;
        this.heard = new Date();
        const msg = JSON.parse(text);
        if (msg.id == null) {
          if (msg.method === "event") this.tell(msg.params);
          continue;
        }
        const call = this.calls.get(msg.id);
        if (!call) continue;
        this.calls.delete(msg.id);
        if (msg.error) call.no(new Error(msg.error.message));
        else call.ok(msg.result);
      }
    } catch {
      // The link is gone either way; `run` connects again.
    }
  }

  private drop(wire: Wire) {
    if (this.wire !== wire) return;
    this.wire = undefined;
    this.over?.();
    void wire.close().catch(() => {});
    for (const [id, c] of this.calls)
      if (WRITES.has(c.method) || c.method === "watch_threads") {
        this.calls.delete(id);
        c.no(new Error(DROPPED));
      }
    this.set({ at: "away", why: this.away() });
    this.tell({ topic: "dropped" });
  }

  private fail(why: string) {
    const calls = [...this.calls.values()];
    this.calls.clear();
    for (const c of calls) c.no(new Error(why));
  }

  private tell(msg: Data) {
    this.listeners.forEach((fn) => fn(msg));
  }

  private put(c: Call) {
    const wire = this.wire;
    if (!wire || this.state.at === "waiting") return;
    const text = JSON.stringify({ jsonrpc: "2.0", id: c.id, method: c.method, params: c.params });
    this.sending = this.sending
      .then(() => (this.wire === wire ? wire.send(text) : undefined))
      .catch((e) => {
        // Too long to send is this call's own fault. After any other the stream may hold half a frame, so it is done.
        if (!said(e).includes("too long")) return this.drop(wire);
        if (this.calls.delete(c.id)) c.no(e as Error);
      });
  }

  call = async <T = any>(method: string, params: Data = {}): Promise<T> => {
    if (HEAVY.has(method)) {
      const key = method + JSON.stringify(params);
      const now = Date.now();
      const at = Math.max(now, (this.last.get(key) ?? 0) + GAP);
      this.last.set(key, at);
      if (at > now) await wait(at - now);
    }
    if (this.state.at === "refused") throw new Error(this.state.why);
    if ((!this.wire || this.state.at === "waiting") && WRITES.has(method)) throw new Error(AWAY);
    return new Promise<T>((ok, no) => {
      const c = { id: ++this.ids, method, params, ok, no };
      this.calls.set(c.id, c);
      this.put(c);
    });
  };

  /** The threads on screen: only these stream their words here. Told again on every connection. */
  watch(threads: string[]) {
    this.open = threads;
    if (this.wire) void this.call("watch_threads", { threads }).catch(() => {});
  }

  /** The page is back on screen or the network came back. A link that slept can look open and carry nothing. */
  async check() {
    this.tries = 0;
    if (this.state.at === "waiting") return;
    if (!this.wire) return this.wake?.();
    const wire = this.wire;
    const alive = this.call("watch_threads", { threads: this.open }).then(() => true, () => true);
    if (await Promise.race([alive, wait(WAKE).then(() => false)])) return;
    this.drop(wire);
  }

  end() {
    this.ended = true;
    this.wake?.();
    this.over?.();
    void this.wire?.close().catch(() => {});
  }

  /** The person cancelled a new link. Done once the computer was told, so the page may go then. */
  async cancel() {
    const wire = this.wire;
    this.wire = undefined;
    this.end();
    await Promise.race([wire?.cancel?.().catch(() => {}), wait(2000)]);
  }
}
