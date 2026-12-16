import { createContext, useCallback, useEffect, useRef, useState } from "react";
import { connect, reason, rpc, subscribe, type ConnectLink, type ConnectMachine, type ConnectStatus, type Data } from "./api";
import { Monitor } from "./icons";
import { Item } from "./menu";

export function useConnect() {
  const [status, setStatus] = useState<ConnectStatus>();
  const [rows, setRows] = useState<ConnectMachine[]>([]);
  const [error, fail] = useState("");
  const [busy, setBusy] = useState(false);
  // A sign-in asked for from elsewhere (the profile menu), which Nova Connect's sign-in starts when it shows.
  const [asked, ask] = useState<"github">();
  // A Nova Connect offered by sequence://connect/<host>, waiting for the person to say yes or no.
  const [offered, offer] = useState<ConnectLink>();
  const version = useRef(0);
  const changed = useCallback((next: ConnectStatus) => {
    const id = ++version.current;
    setStatus(next);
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
      if (id === version.current) changed(next);
    } catch (e) {
      if (id !== version.current) return;
      setRows([]);
      setStatus(undefined);
      fail(reason(e));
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
  return { status, rows, error, busy, changed, refreshStatus, update, asked, ask, offered, offer };
}

// Yes to sequence://connect/<host>: main.cjs checks the host's /health answers as Nova Connect and gives back the address
// (https, or http only for this computer), and only then is it saved. A failed check saves nothing.
export async function adoptConnect(host: string, check = window.nova.connectCheck) {
  if (!check) throw Error("This version of Nova cannot check a Nova Connect address");
  const url = await check(host);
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
// session registered cannot be admitted by a click; the bridge checks the code before it asks the registry.
export function Admit({ machine, busy, update }: {
  machine: ConnectMachine;
} & Pick<ReturnType<typeof useConnect>, "busy" | "update">) {
  if (machine.this || machine.state !== "Pending") return null;
  return <form className="connectAdmit" onSubmit={(e) => {
    e.preventDefault();
    const code = (e.currentTarget.elements.namedItem("code") as HTMLInputElement | null)?.value ?? "";
    // A refusal is already shown by update().
    return update(connect.admit(machine.key, code)).catch(() => undefined);
  }}>
    <input name="code" required autoComplete="off" spellCheck={false} maxLength={40}
      placeholder="Code shown on that computer" aria-label={"Code shown on " + machine.name} />
    <button className="primary" disabled={busy}>Admit</button>
  </form>;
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

// Resolve by thread id, never by a display name shared by several machines.
export async function previewUrl(address: string, thread: string, mesh: Data) {
  const owner = mesh.projects.flatMap((p: Data) => p.threads)
    .find((t: Data) => t.thread_id === thread);
  if (owner?.this_machine) return address;
  const url = new URL(address);
  if (!owner?.machine_key) throw Error("Could not find this thread’s computer.");
  if (url.protocol !== "http:" || Number(url.port) < 1024)
    throw Error("Remote previews need an HTTP port from 1024 to 65535.");
  const local = new URL((await connect.port_forward(owner.machine_key, Number(url.port))).url);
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
