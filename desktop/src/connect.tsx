import { createContext, useCallback, useEffect, useRef, useState } from "react";
import { connect, queries, reason, rpc, subscribe, type ConnectAuth, type ConnectLink, type ConnectMachine, type ConnectStatus, type Data, type SignInMethod } from "./api";
import { Monitor } from "./icons";
import { Item } from "./menu";

// Follow the existing Connect machine refresh, even for a quiet thread. Never ask from a row or on streamed edits.
export function useOwnerFolder(thread: string | undefined, owner: ConnectMachine | undefined, online: boolean) {
  const [reply, set] = useState<{ thread: string; owner: ConnectMachine; path: string }>();
  useEffect(() => {
    set(undefined);
    if (!thread || !owner) return;
    if (!online) {
      queries.refresh(["detail"], thread);
      return;
    }
    let live = true;
    // Connect sends fresh machine rows every 30 s. Failed admission checks can stop those updates entirely.
    const expiry = window.setTimeout(() => { live = false; set(undefined); }, 60_000);
    void rpc("owner_folder", { thread, machine_key: owner.key }).then(path => {
      if (live) set(path ? { thread, owner, path } : undefined);
    }, () => { if (live) set(undefined); });
    return () => { live = false; window.clearTimeout(expiry); };
  }, [thread, owner, online]);
  return online && reply && reply.thread === thread && reply.owner === owner ? reply.path : undefined;
}

const STATE_WORDS = {
  this: ["This computer", "green"], online: ["Online", "green"], connecting: ["Connecting", "muted"],
  allow: ["Waiting for you to allow it", "NeedsYou"], waiting: ["Waiting to be allowed", "NeedsYou"],
  offline: ["Offline", "muted"], update: ["Needs an update", "NeedsYou"], removed: ["Access removed", "red"],
} as const;

/** The one word a computer's row shows, and its tone. A state this app does not know reads Offline (fail closed). */
export function machineWord(m: Pick<ConnectMachine, "status" | "online" | "seen_at" | "version">, now = Date.now()) {
  const status = m.status ?? (m.online ? "online" : "offline");
  const [word, tone] = Object.hasOwn(STATE_WORDS, status) ? STATE_WORDS[status] : STATE_WORDS.offline;
  if (status === "update" && m.version) return { word: word + " (" + m.version + ")", tone };
  if (word === "Offline" && m.seen_at) return { word: "Offline since " + seenWords(m.seen_at, now), tone };
  return { word, tone };
}

/** When a computer was last seen: a time today, else a date; nothing when unknown. */
export function seenWords(at?: number | null, now = Date.now()) {
  if (!at) return undefined;
  const d = new Date(at);
  return d.toDateString() === new Date(now).toDateString()
    ? d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })
    : d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

/** Whether a thread's computer is not online, once the fleet has been read: a computer it does not list is not online
 *  (fail closed), and a local thread (no key) never is marked. */
export function ownerOffline(machines: { key?: string; online?: boolean }[], key: string | null | undefined, read: boolean) {
  return !!key && read && !machines.find((m) => m.key === key)?.online;
}

/** Why the composer's local-only toggles are off while another computer is picked. */
export const remoteOff = {
  worktree: "Another computer runs this in its own work folder. Pick This computer to use a new worktree.",
  multiplayer: "Multiplayer threads run on this computer. Pick This computer to share one.",
};

// The thread's own route can be ready before Connect has returned its full list. Never promote a pending or
// revoked computer, or use the previous thread's response while navigating.
export function copyOwner(machines: Data[], key: string, thread: string, host?: Data): Data | undefined {
  const row = machines.find(m => m.key === key);
  if (row?.this || (row?.state && row.state !== "Active")) return;
  return host?.thread === thread && host.online ? { ...row, key, online: true } : row;
}

export function useConnect() {
  const [status, setStatus] = useState<ConnectStatus>();
  const [rows, setRows] = useState<ConnectMachine[]>([]);
  const [error, fail] = useState("");
  const [busy, setBusy] = useState(false);
  // "open" waits for the configured server to name its sign-ins after an unread profile menu.
  const [asked, ask] = useState<"github" | "open">();
  // A Nova Connect offered by sequence://connect/<host>, waiting for the person to say yes or no.
  const [offered, offer] = useState<ConnectLink>();
  // The Add a device invite a connect link carried, after the person's yes: held in memory only (never saved, logged
  // or shown) for the sign-in it waits on, sent once this computer waits on that server (JoinDevice), else let go.
  const [invite, hold] = useState<ConnectLink>();
  // This computer was let into the account while the app watched (its row went from Pending to Active): said once.
  const [joined, join] = useState(false);
  const mine = useRef<string>(undefined);
  const version = useRef(0);
  const changed = useCallback((next: ConnectStatus) => {
    const id = ++version.current;
    queries.observeConnectStatus(next);
    if (joinedEdge(mine.current, next)) join(true);
    mine.current = next.signed_in ? next.machine?.state : undefined;
    setStatus(next);
    if (next.signed_in) ask(undefined);
    fail("");
    if (!next.bound) {
      setRows(next.machine ? [next.machine] : []);
      return;
    }
    setRows((list) => [
      ...next.pending,
      ...list.filter((m) => m.state !== "Pending" && !next.pending.some((p) => p.key === m.key)),
    ]);
    connect.machines().then(
      (list) => { if (id === version.current) setRows(list); },
      (e) => {
        if (id !== version.current) return;
        setRows([]);
        fail(reason(e));
      },
    );
  }, []);
  const refreshStatus = useCallback(async () => {
    const id = ++version.current;
    try {
      const next = await connect.status();
      if (id !== version.current) return false;
      changed(next);
      return !next.signed_in;
    } catch (e) {
      if (id !== version.current) return false;
      setRows([]);
      setStatus(undefined);
      fail(reason(e));
      return false;
    }
  }, [changed]);
  useEffect(() => {
    void refreshStatus();
    const off = subscribe("connect://status", changed);
    return () => { version.current++; off(); };
  }, [changed, refreshStatus]);
  useEffect(() => {
    if (!status?.signed_in || status.bound || status.machine?.state === "Revoked") return;
    const timer = setTimeout(refreshStatus, 2000);
    return () => clearTimeout(timer);
  }, [status, refreshStatus]);
  useEffect(() => {
    if (!invite) return;
    const timer = setTimeout(() => hold(undefined), INVITE_MS);
    return () => clearTimeout(timer);
  }, [invite]);
  useEffect(() => {
    if (invite && inviteFate(status) === "drop") hold(undefined);
  }, [invite, status]);
  async function update(op: Promise<ConnectStatus>) {
    setBusy(true);
    try {
      changed(await op);
    } catch (e) {
      fail(reason(e));
      throw e;
    } finally {
      setBusy(false);
    }
  }
  return { status, rows, error, busy, changed, refreshStatus, update, asked, ask, offered, offer, invite, hold,
    joined, seenJoined: () => join(false) };
}

/** Whether `next` is the moment this computer joined: signed in, its row Active, where the last status read said
 *  Pending. A first read that finds it Active already (a relaunch) is no join. */
export const joinedEdge = (before: string | undefined, next: ConnectStatus) =>
  before === "Pending" && next.signed_in && next.machine?.state === "Active";

/** The threads of the person's other computers this one now shows. */
export const arrived = (threads: { copy?: boolean; machine_key?: string | null; machine_transport?: string }[]) =>
  threads.filter((t) => t.copy || (!!t.machine_key && !!t.machine_transport && t.machine_transport !== "local")).length;

// An Add a device invite lives ten minutes (TTL_MS in crates/seq-shell/src/connect_invite.rs): one held goes with it.
const INVITE_MS = 10 * 60 * 1000;

/** What a held invite does as Connect's status stands: kept while this computer signs in, sent once it waits to be
 *  admitted, else let go (already in the account, or removed from it). */
export function inviteFate(status?: ConnectStatus): "keep" | "join" | "drop" {
  if (!status?.signed_in || !status.machine) return "keep";
  return !status.bound && status.machine.state === "Pending" ? "join" : "drop";
}

/** Only a successful response from a server that predates auth offers all three. */
export const offeredSignIns = (auth?: ConnectAuth["auth"]): SignInMethod[] =>
  auth === null ? ["github", "google", "email"] : Array.isArray(auth) ? auth : [];

export function menuSignIn(auth?: ConnectAuth["auth"]): "github" | "open" | "setup" {
  if (auth === undefined) return "open";
  const methods = offeredSignIns(auth);
  return methods.includes("github") ? "github" : methods.length ? "open" : "setup";
}

/** The account server in effect (`account_url`); `found` is the Nova Connect a linked computer of the person's uses. */
export type ConnectServer = { url?: string | null; from?: string | null; found?: string };

const hostOf = (url?: string | null) => {
  try {
    return new URL(url || "").host;
  } catch {
    return "";
  }
};

/** What sequence://connect/<host>[#invite] may do here. Fail closed: with Connect's status unread this computer may be
 *  signed in, and SEQUENCE_ID_URL wins over any address saved here. Signed out it may only adopt the host (then sign
 *  in, and join with the invite once waiting); signed in it may only join, with an invite, the very server this
 *  computer waits on; anything else is refused with the reason. `wait` until both the status and the address are read. */
export type LinkUse = "wait" | "adopt" | "join" | { refused: string };
export function linkUse(link: ConnectLink, status: ConnectStatus | undefined, failed: boolean,
  server?: ConnectServer): LinkUse {
  if (failed) return { refused: "Nova could not check whether this computer is signed in" };
  if (!status) return "wait";
  const signedIn = { refused: "Nova Connect is already signed in here" };
  if (status.signed_in) {
    if (!link.fragment || inviteFate(status) !== "join") return signedIn;
    if (!server) return "wait";
    return hostOf(server.url) === link.host ? "join" : signedIn;
  }
  if (!server) return "wait";
  if (server.from === "env") return { refused: "SEQUENCE_ID_URL sets the account server here" };
  return "adopt";
}

/** The Add a device link a connect link's invite came from, as `connect.invite_join` takes it: https, or http only for
 *  this computer itself, the same rule main.cjs checks the host by. */
export const inviteLink = ({ host, fragment = "" }: ConnectLink) =>
  (/^(localhost|127\.0\.0\.1)(:\d+)?$/.test(host) ? "http://" : "https://") + host + "/add#" + fragment;

/** The link JoinDevice sends for a held invite: only while the account server in effect is the invite's own host. */
export const inviteFor = (invite: ConnectLink | undefined, server?: ConnectServer) =>
  invite && hostOf(server?.url) === invite.host ? inviteLink(invite) : undefined;

// Yes to sequence://connect/<host>: main.cjs checks the host's /health answers as Nova Connect and gives back the address
// (https, or http only for this computer), and only then is it saved. A failed check saves nothing.
export async function adoptConnect(host: string, check = window.nova.connectCheck, current = () => true) {
  if (!check) throw Error("This version of Nova cannot check a Nova Connect address");
  const url = await check(host);
  if (!current()) return;
  await rpc("account_set_url", { url });
  return url;
}

export const ConnectContext = createContext<ReturnType<typeof useConnect> | null>(null);

// Who the profile menu says this is: the person's Nova Connect account, else this computer's own local profile. An
// agent's subscription (a Claude plan, say) is never the person's identity.
export function profileOf(status: ConnectStatus | undefined, machine: string) {
  return status?.signed_in && status.person
    ? { name: status.person.email || "Nova account", detail: "Nova Connect", signedIn: true }
    : { name: machine || "This computer", detail: "Local profile", signedIn: false };
}

// The person types the code the new computer shows. The row never carries it, so a look-alike row a phished
// session registered cannot be admitted by a click; the bridge checks the code before it asks the registry. A computer
// this one already links (the person's GitHub account, or a pairing code, proved its key) takes one Allow instead.
export function Admit({ machine, busy, update }: {
  machine: ConnectMachine;
} & Pick<ReturnType<typeof useConnect>, "busy" | "update">) {
  if (machine.this || machine.state !== "Pending") return null;
  // A refusal is already shown by update().
  if (machine.linked) return <button className="sq solid" disabled={busy}
    onClick={() => update(connect.allow(machine.key)).catch(() => undefined)}>Allow</button>;
  return <form className="connectAdmit" onSubmit={(e) => {
    e.preventDefault();
    const code = (e.currentTarget.elements.namedItem("code") as HTMLInputElement | null)?.value ?? "";
    // A refusal is already shown by update().
    return update(connect.admit(machine.key, code)).catch(() => undefined);
  }}>
    <input name="code" required autoComplete="off" spellCheck={false} maxLength={40}
      placeholder="Verification code" aria-label={"Code shown on " + machine.name} />
    <button className="primary" disabled={busy}>Admit</button>
  </form>;
}

// Once, on the computer that just joined: what Allow on the other one unlocked here.
export function JoinedNotice({ threads, close }: { threads: number; close: () => void }) {
  return <section className="connectToast" role="status">
    <div className="flex items-center gap-2"><Monitor /><b>This computer is in your account now</b></div>
    <p>{threads === 1 ? "1 thread from your other computers is in your sidebar."
      : threads ? threads + " threads from your other computers are in your sidebar."
      : "Threads from your other computers appear in your sidebar as they arrive."}</p>
    <div className="flex items-center gap-2">
      <button className="sq solid" autoFocus onClick={close}>OK</button>
    </div>
  </section>;
}

export function destinations(rows: ConnectMachine[]) {
  return rows.filter((m) => !m.this && m.state === "Active" && m.online);
}

export function HandoffItem({ machine, thread, begin, done, fail }: {
  machine: ConnectMachine;
  thread: string;
  begin: () => void;
  done: (message: string) => void;
  fail: (message: string) => void;
}) {
  return <Item icon={Monitor} label={machine.name} hint={machine.fingerprint}
    onClick={async () => {
      begin();
      try {
        await connect.handoff(machine.key, thread);
        done("Thread copied to " + machine.name);
      } catch (e) {
        fail(reason(e));
      }
    }} />;
}

// A replacement can reuse the thread number while the mesh request is in flight.
export async function previewUrl(address: string, thread: string, mesh: Data, previewUid: string | null | undefined) {
  const owner = mesh.projects.flatMap((p: Data) => p.threads)
    .find((t: Data) => t.thread_id === thread);
  if (!previewUid || owner?.preview_uid !== previewUid) throw Error("Preview unavailable.");
  if (owner.this_machine) return address;
  const url = new URL(address);
  if (!owner?.machine_key) throw Error("Preview unavailable.");
  if (url.protocol !== "http:" || Number(url.port) < 1024)
    throw Error("Remote previews need an HTTP port from 1024 to 65535.");
  const local = new URL((await connect.port_forward(owner.machine_key, Number(url.port), thread, previewUid)).url);
  if (local.protocol !== "http:" || local.hostname !== "127.0.0.1" || !local.port)
    throw Error("Invalid forwarded address.");
  local.pathname = url.pathname;
  local.search = url.search;
  local.hash = url.hash;
  return local.href;
}

export function promptLocation(thread: string | undefined, project: string | undefined, machine: string, worktree: boolean) {
  return thread ? { thread_id: thread, worktree: false } : { project, machine, worktree };
}
