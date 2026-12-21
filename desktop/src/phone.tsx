import { useEffect, useState } from "react";
import { endsIn, QrTile } from "./add_device";
import { reason, rpc, subscribe, type PhoneStatus } from "./api";
import { Row, Toggle } from "./pages";

// Settings > Phone: one code, scanned once. The phone's browser then opens this computer's threads over a link that is
// encrypted between the two (docs/CORE-API.md, "Phone access").
export function PhoneView({ status, now, busy, error, copied, connect, copy, turn, forget }: {
  status?: PhoneStatus;
  now: number;
  busy: boolean;
  error?: string;
  copied: boolean;
  connect: () => void;
  copy: (link: string) => void;
  turn: (on: boolean) => void;
  forget: (key: string) => void;
}) {
  const code = status?.code && status.code.until_ms > now ? status.code : null;
  const devices = status?.devices ?? [];
  return (
    <>
      <div className="phonePair">
        {code && <QrTile link={code.link} />}
        <div>
          {code ? <>
            <ol>
              <li>Point your phone's camera at the code.</li>
              <li>Open the link. Your threads appear.</li>
            </ol>
            <div className="phoneActs">
              <button type="button" className="sq row" onClick={() => copy(code.link)}>{copied ? "Copied" : "Copy link"}</button>
              <span className="muted">{endsIn(code.until_ms, now)}</span>
            </div>
          </> : <>
            <p>Read your threads, answer agents and start work from your phone or any browser. No account and nothing to install.</p>
            <button type="button" className="sq solid" disabled={busy || !status} onClick={connect}>
              {busy ? "Making a code…" : devices.length ? "Connect another" : "Connect a phone"}
            </button>
          </>}
        </div>
      </div>
      {(error || status?.error) && <p role="alert">{error || status?.error}</p>}
      {(status?.on || !!devices.length) && <>
        <h3>Devices</h3>
        <section className="group">
          <Row title="Phone access" note={status!.on ? "Paired devices can connect while this computer is awake" : "Off: no device can connect"}>
            <Toggle name="Phone access" checked={status!.on} change={() => turn(!status!.on)} />
          </Row>
          {devices.map((d) => (
            <Row key={d.key} title={d.name} note={d.online ? "Connected now" : "Last here " + new Date(d.seen_ms).toLocaleString()}>
              <button type="button" className="sq row danger" aria-label={"Remove " + d.name} disabled={busy} onClick={() => forget(d.key)}>Remove</button>
            </Row>
          ))}
        </section>
      </>}
      <p className="muted">This computer runs everything. A public relay passes the encrypted traffic and cannot read it.</p>
    </>
  );
}

export default function PhoneSettings() {
  const [status, set] = useState<PhoneStatus>();
  const [busy, hold] = useState(false);
  const [error, fail] = useState("");
  const [copied, mark] = useState(false);
  const [now, tick] = useState(Date.now);
  const ask = (call: Promise<PhoneStatus>) => {
    hold(true);
    fail("");
    call.then(set, (e) => fail(reason(e))).finally(() => { tick(Date.now()); hold(false); });
  };
  useEffect(() => {
    const read = () => rpc("phone.status").then(set, (e) => fail(reason(e)));
    void read();
    const off = subscribe("phone://changed", () => void read());
    // The code is only good while it is on screen.
    return () => { off(); void rpc("phone.code_close").catch(() => {}); };
  }, []);
  const until = status?.code?.until_ms;
  useEffect(() => {
    mark(false);
    if (!until) return;
    const t = setInterval(() => tick(Date.now()), 1000);
    return () => clearInterval(t);
  }, [until]);
  return <PhoneView status={status} now={now} busy={busy} error={error} copied={copied}
    connect={() => ask(rpc("phone.code"))}
    copy={(link) => void navigator.clipboard.writeText(link).then(() => mark(true))}
    turn={(on) => ask(rpc("phone.set", { on }))}
    forget={(key) => ask(rpc("phone.forget", { key }))} />;
}
