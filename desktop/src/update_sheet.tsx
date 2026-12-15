// The update's screens, loaded once an update waits: the rail's cloud button, and the sheet with the release notes
// since this version, this computer's update, and the same update asked of every other online computer over Connect.
import { useContext, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { connect, rpc, type ConnectMachine, type UpdateOffer } from "./api";
import { ConnectContext, destinations } from "./connect";
import { glyph, Monitor, X } from "./icons";
import { atLeast, useUpdate, type Step } from "./update";
import type { UpdateResume } from "./api";

// Phosphor Regular cloud-arrow-down.
const CloudArrowDown = glyph(
  "M248,128a87.34,87.34,0,0,1-17.6,52.81,8,8,0,1,1-12.8-9.62A71.34,71.34,0,0,0,232,128a72,72,0,0,0-144,0,8,8,0,0,1-16,0,88,88,0,0,1,3.29-23.88C74.2,104,73.1,104,72,104a48,48,0,0,0,0,96H96a8,8,0,0,1,0,16H72A64,64,0,1,1,81.29,88.68,88,88,0,0,1,248,128Zm-69.66,42.34L160,188.69V128a8,8,0,0,0-16,0v60.69l-18.34-18.35a8,8,0,0,0-11.32,11.32l32,32a8,8,0,0,0,11.32,0l32-32a8,8,0,0,0-11.32-11.32Z",
);

export function UpdateRail({ offer, open, expanded }: { offer: UpdateOffer | null; open: () => void; expanded: boolean }) {
  if (!offer) return null;
  return (
    <button className="updateRail" title={"Update to v" + offer.latest} aria-haspopup="dialog"
      aria-expanded={expanded} data-trigger onClick={open}>
      <CloudArrowDown />
      <i className="updateDot" aria-hidden="true" />
    </button>
  );
}


export type FleetState = "Queued" | "Updating" | "Updated" | "Offline" | "Failed";
export type Fleet = Record<string, { name: string; state: FleetState; since?: number }>;
/** How long a computer has to come back on the new version before its row says Failed and polling stops. */
export const FLEET_DEADLINE = 10 * 60 * 1000;

/** Ask every online computer to update to `version`, one row each; a computer that cannot be reached is Offline. */
export async function dispatchFleet(
  targets: ConnectMachine[],
  version: string,
  set: (key: string, name: string, state: FleetState) => void,
  send: (key: string, version: string) => Promise<unknown> = (key, version) => rpc("connect.update", { key, version }),
) {
  targets.forEach((m) => set(m.key, m.name, "Queued"));
  await Promise.all(
    targets.map((m) =>
      send(m.key, version).then(
        () => set(m.key, m.name, "Updating"),
        () => set(m.key, m.name, "Offline"),
      )),
  );
}

/**
 * A fleet's rows after a fresh machine list: a computer that now runs `version` or later is Updated, and one still
 * updating past [`FLEET_DEADLINE`] is Failed, so nothing is polled for ever.
 */
export function settle(fleet: Fleet, rows: ConnectMachine[], version: string, now = Date.now()): Fleet {
  const next = { ...fleet };
  for (const [key, row] of Object.entries(fleet)) {
    if (row.state !== "Updating") continue;
    const m = rows.find((r) => r.key === key);
    if (m?.online && atLeast(m.version, version)) next[key] = { ...row, state: "Updated" };
    else if (now - (row.since ?? now) > FLEET_DEADLINE) next[key] = { ...row, state: "Failed" };
  }
  return next;
}

/**
 * One read of the machine list, as the change it makes to the fleet. A read that fails still counts toward the
 * deadline, so a computer that cannot be read turns Failed instead of being polled for ever.
 */
export const pollFleet = (read: () => Promise<ConnectMachine[]>, version: string, now = Date.now) =>
  read().then(
    (list) => (f: Fleet) => settle(f, list, version, now()),
    () => (f: Fleet) => settle(f, [], version, now()),
  );

export function UpdateSheet({ offer, step, install, refresh, clear, rows, close, openExternal }: {
  offer: UpdateOffer;
  step: Step;
  install: () => void;
  refresh: () => Promise<UpdateOffer | null>;
  clear: () => void;
  rows: ConnectMachine[];
  close: () => void;
  openExternal: (url: string) => void;
}) {
  const [fleet, setFleet] = useState<Fleet>({});
  const [sending, setSending] = useState(false);
  const [checking, setChecking] = useState(false);
  const targets = destinations(rows);
  const busy = step.kind === "download" || step.kind === "relaunch";
  const waiting = Object.values(fleet).some((r) => r.state === "Updating");
  // While a computer is updating, read the machine list every five seconds until each says the new version.
  useEffect(() => {
    if (!waiting) return;
    let live = true, timer: ReturnType<typeof setTimeout>;
    const read = () => {
      timer = setTimeout(() => pollFleet(connect.machines, offer.latest).then((next) => {
        if (live) setFleet(next);
      }).finally(() => live && read()), 5000);
    };
    read();
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [waiting, offer.latest]);
  const pct = step.kind === "download" && step.total > 0 ? Math.round((step.done / step.total) * 100) : 0;
  return (
    <div className="mask" onMouseDown={(e) => {
      if (!busy && e.target === e.currentTarget) close();
    }}>
      <section className="updateSheet enter" role="dialog" aria-modal="true" aria-label="Update Nova"
        onKeyDown={(e) => e.key === "Escape" && !busy && close()}>
        <div className="updateHead">
          <span className="updateJump">
            <small>Update available</small>
            <b>{"v" + offer.current}<span aria-hidden="true">{"→"}</span>{"v" + offer.latest}</b>
          </span>
          <button className="sq ghost" title="Close" disabled={busy} onClick={close}><X /></button>
        </div>
        <div className="updateNotes">
          {offer.releases.map((r) => (
            <div key={r.version}>
              <h3>{"v" + r.version}</h3>
              {r.notes.length > 0 ? (
                <ul>{r.notes.map((n) => <li key={n}>{n}</li>)}</ul>
              ) : (
                <p>Fixes and improvements.</p>
              )}
            </div>
          ))}
        </div>
        {step.kind === "download" && (
          <div className="updateBar" role="progressbar" aria-label="Downloading the update"
            aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} data-known={step.total > 0 || undefined}>
            <i style={{ "--p": pct + "%" } as React.CSSProperties} />
          </div>
        )}
        {step.kind === "relaunch" && <p className="updateNote">Verified. Nova is restarting and will reopen this thread.</p>}
        {step.kind === "error" && (
          <p className="updateNote bad" role="alert">
            {step.message}
            <button className="link" onClick={clear}>Dismiss</button>
          </p>
        )}
        {Object.keys(fleet).length > 0 && (
          <ul className="fleetList" aria-label="Other computers">
            {Object.entries(fleet).map(([key, row]) => (
              <li key={key}>
                <Monitor />
                <span className="truncate">{row.name}</span>
                <em data-state={row.state}>{row.state}</em>
              </li>
            ))}
          </ul>
        )}
        <div className="updateFoot">
          <button className="sq solid" disabled={busy} onClick={install}>
            {step.kind === "error" ? "Try again" : step.kind === "download" ? "Downloading" : "Update this computer"}
          </button>
          {targets.length > 0 && (
            <button className="sq" disabled={sending} onClick={async () => {
              setSending(true);
              try {
                await dispatchFleet(targets, offer.latest, (key, name, state) =>
                  setFleet((f) => ({ ...f, [key]: { name, state, since: Date.now() } })));
              } finally {
                setSending(false);
              }
            }}>
              {"Update all online machines (" + targets.length + ")"}
            </button>
          )}
          <button className="link" onClick={() => openExternal(offer.url)}>Release notes on GitHub</button>
          <button className="link" disabled={checking || busy} onClick={async () => {
            setChecking(true);
            try {
              await refresh();
            } catch {
              // Offline: the offer already shown stays.
            } finally {
              setChecking(false);
            }
          }}>{checking ? "Checking" : "Check now"}</button>
        </div>
      </section>
    </div>
  );
}

/**
 * The in-app update, mounted once in the rail: the check and the Connect ask it hears, the thread to reopen after a
 * restart, the cloud button while an update waits, and the sheet (drawn over the whole window) while it is open.
 */
export function UpdateHost({ thread, page, go }: UpdateResume & { go: (page: string, id?: string) => void }) {
  const updates = useUpdate(() => ({ thread, page }));
  const back = useRef(go);
  back.current = go;
  const [open, setOpen] = useState(false);
  const rows = useContext(ConnectContext)?.rows ?? [];
  useEffect(() => {
    window.nova.update?.("resume").then((s) => {
      if (s?.thread) back.current("Thread", s.thread);
      else if (s?.page) back.current(s.page);
    }, () => {});
  }, []);
  if (!updates.offer) return null;
  return (
    <>
      <UpdateRail offer={updates.offer} expanded={open} open={() => setOpen((o) => !o)} />
      {open && createPortal(
        <UpdateSheet offer={updates.offer} step={updates.step} install={updates.install} refresh={updates.refresh}
          clear={updates.clear} rows={rows} close={() => setOpen(false)}
          openExternal={(url) => void window.nova.openExternal(url)} />,
        document.body,
      )}
    </>
  );
}
