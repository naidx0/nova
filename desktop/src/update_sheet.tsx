// The update sheet, loaded when it opens: the release notes since this version, this computer's update, and the
// same update asked of every other online computer over Connect.
import { useEffect, useState } from "react";
import { connect, type ConnectMachine, type UpdateOffer } from "./api";
import { destinations } from "./connect";
import { Monitor, X } from "./icons";
import { atLeast, type Step } from "./update";

export type FleetState = "Queued" | "Updating" | "Updated" | "Offline";
export type Fleet = Record<string, { name: string; state: FleetState }>;

/** Ask every online computer to update to `version`, one row each; a computer that cannot be reached is Offline. */
export async function dispatchFleet(
  targets: ConnectMachine[],
  version: string,
  set: (key: string, name: string, state: FleetState) => void,
  send: (key: string, version: string) => Promise<unknown> = connect.update,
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

/** A fleet's rows after a fresh machine list: a computer that now runs `version` or later is Updated. */
export function settle(fleet: Fleet, rows: ConnectMachine[], version: string): Fleet {
  const next = { ...fleet };
  for (const [key, row] of Object.entries(fleet)) {
    const m = rows.find((r) => r.key === key);
    if (row.state === "Updating" && m?.online && atLeast(m.version, version)) next[key] = { ...row, state: "Updated" };
  }
  return next;
}

export function UpdateSheet({ offer, step, install, clear, rows, close, openExternal }: {
  offer: UpdateOffer;
  step: Step;
  install: () => void;
  clear: () => void;
  rows: ConnectMachine[];
  close: () => void;
  openExternal: (url: string) => void;
}) {
  const [fleet, setFleet] = useState<Fleet>({});
  const [sending, setSending] = useState(false);
  const targets = destinations(rows);
  const busy = step.kind === "download" || step.kind === "relaunch";
  const waiting = Object.values(fleet).some((r) => r.state === "Updating");
  // While a computer is updating, read the machine list every five seconds until each says the new version.
  useEffect(() => {
    if (!waiting) return;
    let live = true, timer: ReturnType<typeof setTimeout>;
    const read = () => {
      timer = setTimeout(() => connect.machines().then(
        (list) => live && setFleet((f) => settle(f, list, offer.latest)),
        () => {},
      ).finally(() => live && read()), 5000);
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
        <header>
          <span className="updateJump">
            <small>Update available</small>
            <b>{"v" + offer.current}<span aria-hidden="true">{"→"}</span>{"v" + offer.latest}</b>
          </span>
          <button className="sq ghost" title="Close" disabled={busy} onClick={close}><X /></button>
        </header>
        <div className="updateNotes">
          {offer.releases.map((r) => (
            <section key={r.version}>
              <h3>{"v" + r.version}</h3>
              {r.notes.length > 0 ? (
                <ul>{r.notes.map((n) => <li key={n}>{n}</li>)}</ul>
              ) : (
                <p>Fixes and improvements.</p>
              )}
            </section>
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
        <footer>
          <button className="sq solid" disabled={busy} onClick={install}>
            {step.kind === "error" ? "Try again" : step.kind === "download" ? "Downloading" : "Update this computer"}
          </button>
          {targets.length > 0 && (
            <button className="sq" disabled={sending} onClick={async () => {
              setSending(true);
              try {
                await dispatchFleet(targets, offer.latest, (key, name, state) =>
                  setFleet((f) => ({ ...f, [key]: { name, state } })));
              } finally {
                setSending(false);
              }
            }}>
              {"Update all online machines (" + targets.length + ")"}
            </button>
          )}
          <button className="link" onClick={() => openExternal(offer.url)}>Release notes on GitHub</button>
        </footer>
      </section>
    </div>
  );
}
