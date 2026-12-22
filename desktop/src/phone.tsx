import { useEffect, useState } from "react";
import { endsIn, QrTile } from "./add_device";
import { reason, rpc, subscribe, type KnownComputers, type PhoneStatus } from "./api";
import { useNow } from "./message";
import { Row, Toggle } from "./pages";

type Devices = PhoneStatus["devices"];
const source = (devices: Devices, d: Devices[number]) => devices.find(p => p.key === d.by)?.name;
export function introductions(devices: Devices, shown: Set<string>) {
  const messages: string[] = [];
  for (const d of devices) {
    const by = source(devices, d);
    const id = d.key + "/" + d.added_ms;
    if (!by || shown.has(id) || d.unsaved) continue;
    shown.add(id);
    messages.push(d.name + " was added by " + by + ".");
  }
  return messages;
}
function description(devices: Devices, d: Devices[number], note: string) {
  const by = source(devices, d);
  const children = devices.filter(child => child.chain?.includes(d.key)).map(child => child.name);
  return [note, by && "Added by " + by, children.length ? "Also removes " + children.join(", ") : ""].filter(Boolean).join(". ");
}
type Role = PhoneStatus["devices"][number]["role"];
const seen = (d: PhoneStatus["devices"][number]) =>
  d.unsaved ? "Removed, still saving. Keep Nova open." : (d.role === "computer" ? "Full control. " : "") + (d.online ? "Connected now" : !d.seen_ms ? "Offline" : "Last here " + new Date(d.seen_ms).toLocaleString());

// Settings > Phone and computers: one code, used once. A phone's browser then opens this computer's threads, and
// another of the person's computers opens all of Nova here, over a link encrypted between the two
// (docs/CORE-API.md, "Phone access" and "Other computers").
export function PhoneView({ status, now, busy, error, copied, connect, copy, turn, forget, answer, separateComputers }: {
  separateComputers?: boolean;
  status?: PhoneStatus;
  now: number;
  busy: boolean;
  error?: string;
  copied: boolean;
  answer?: (key: string, yes: boolean) => void;
  connect: (role: Role) => void;
  copy: (link: string) => void;
  turn: (on: boolean) => void;
  forget: (key: string) => void;
}) {
  const code = status?.code && status.code.until_ms > now ? status.code : null;
  const devices = status?.devices ?? [];
  const phone = code?.role === "phone" ? code : null;
  const computer = code?.role === "computer" ? code : null;
  const acts = (link: string, until: number) => (
    <div className="phoneActs">
      <button type="button" className="sq row" onClick={() => copy(link)}>{copied ? "Copied" : "Copy link"}</button>
      <span className="muted">{endsIn(until, now)}</span>
    </div>
  );
  return (
    <>
      {status?.pending?.map(p => <section className="group pb-4! mb-4!" key={p.key}>
        <h3>{p.name} wants to connect</h3>
        <p>Check that it shows <b>{p.digits.slice(0,3)} {p.digits.slice(3)}</b>.</p>
        <p>{p.role === "computer"
          ? "Both computers can open each other’s chats, files, terminals and settings. Only allow your own computer."
          : "It can read sessions, answer, reply, stop and start work. No files, terminals or settings."}</p>
        <div className="phoneActs">
          <button className="sq row solid" disabled={busy} onClick={() => answer?.(p.key,true)}>Allow</button>
          <button className="sq row" disabled={busy} onClick={() => answer?.(p.key,false)}>Not mine</button>
        </div>
      </section>)}
      <div className="phonePair">
        {phone && <QrTile link={phone.link} />}
        <div>
          {phone ? <>
            <ol>
              <li>Point your phone's camera at the code.</li>
              <li>Open the link. Check the digits here and press Allow.</li>
            </ol>
            {acts(phone.link, phone.until_ms)}
          </> : <>
            <p>Read your threads, answer agents and start work from your phone or any browser. No account and nothing to install.</p>
            <button type="button" className="sq solid" disabled={busy || !status} onClick={() => connect("phone")}>
              {busy ? "Making a code…" : devices.some((d) => d.role === "phone") ? "Connect another" : "Connect a phone"}
            </button>
          </>}
        </div>
      </div>
      <div className="phonePair">
        <div>
          <p>
            Open this Nova from your other computer. Its link gives that computer full control of Nova here: your threads,
            files, terminals and settings. Use it only for a computer of your own.
          </p>
          {computer ? <>
            <code className="phoneLink">{computer.link}</code>
            <p>On your other computer, paste it in Nova under Settings, Phone and computers. It works once.</p>
            {acts(computer.link, computer.until_ms)}
          </> : (
            <button type="button" className="sq" disabled={busy || !status} onClick={() => connect("computer")}>Let a computer connect</button>
          )}
        </div>
      </div>
      {status?.untold?.map((name,i) => <p key={i}>{name} has not been told yet. If you lost the device, remove it there too.</p>)}
      {(error || status?.error) && <p role="alert">{error || status?.error}</p>}
      {(status?.on || !!devices.length) && <>
        <h3>Can open this computer</h3>
        <p>Remove closes its connection, shells, running project actions and preview. It cannot undo other work or changes that computer made.</p>
        <section className="group">
          <Row title="Phone and computer access" note={status!.on ? "Paired devices can connect while this computer is awake" : "Off: no device can connect"}>
            <Toggle name="Phone and computer access" checked={status!.on} change={() => turn(!status!.on)} />
          </Row>
          {devices.filter(d => !separateComputers || d.role === "phone" || d.unsaved).map((d) => (
            <Row key={d.key} title={d.name} note={description(devices, d, seen(d))}>
              <button type="button" className="sq row danger" aria-label={"Remove " + d.name} disabled={busy} onClick={() => forget(d.key)}>Remove</button>
            </Row>
          ))}
        </section>
      </>}
    </>
  );
}

const answers = (c: KnownComputers["computers"][number], version: string) =>
  c.online == null ? "Looking for it…"
    : !c.online ? "Not answering"
    : c.version && c.version !== version ? `Online with Nova ${c.version}, this one is ${version}` : "Online";

/** The person's other computers, as this one can open them. */
export function ComputersView({ known, busy, error, add, open, rename, forget, confirm, cancel, devices = [] }: {
  devices?: Devices;
  known?: KnownComputers;
  busy: boolean;
  error?: string;
  confirm?: (key: string, digits: string) => void;
  cancel?: () => void;
  add: (link: string) => Promise<boolean>;
  open: (key: string) => void;
  rename: (key: string, name: string) => void;
  forget: (key: string) => void;
}) {
  const joining = known?.joining;
  const detail = (c: KnownComputers["computers"][number], version: string) => {
    const device = devices.find(d => d.key === c.key);
    return device ? description(devices, device, answers(c, version)) : answers(c, version);
  };
  const [naming, name] = useState("");
  const value = (e: React.SyntheticEvent<HTMLFormElement>) => {
    e.preventDefault();
    return String(new FormData(e.currentTarget).get("value")).trim();
  };
  return (
    <>
      <h3>Your other computers</h3>
      {!!known?.computers.length && (
        <section className="group">
          {known.computers.map((c) => naming === c.key ? (
            <form key={c.key} className="phoneForm" onSubmit={(e) => { rename(c.key, value(e)); name(""); }}>
              <input autoFocus required name="value" aria-label={"Name for " + c.name} maxLength={40} defaultValue={c.name} />
              <button className="sq row">Save</button>
              <button type="button" className="sq row" onClick={() => name("")}>Cancel</button>
            </form>
          ) : (
            <Row key={c.key} title={c.name} note={detail(c, known.version)}>
              <div className="phoneActs">
                <button type="button" className="sq row" aria-label={"Open " + c.name} onClick={() => open(c.key)}>Open</button>
                <button type="button" className="sq row" aria-label={"Rename " + c.name} onClick={() => name(c.key)}>Rename</button>
                <button type="button" className="sq row danger" aria-label={"Remove " + c.name} disabled={busy} onClick={() => forget(c.key)}>Remove</button>
              </div>
            </Row>
          ))}
        </section>
      )}
      {joining ? <section className="group">
        <h3>Connecting to {joining.name}</h3>
        <p>Check that your other computer shows <b>{joining.digits.slice(0,3)} {joining.digits.slice(3)}</b>.</p>
        <p>Both computers will have full control of Nova on each other.</p>
        {joining.confirmed ? <p>Press Allow on {joining.name}.</p> :
          <button className="sq row solid" disabled={busy} onClick={() => confirm?.(joining.key, joining.digits)}>Digits match</button>}
        <button className="sq row" onClick={cancel}>Cancel</button>
      </section> : <form className="phoneForm" onSubmit={async (e) => {
        const form = e.currentTarget;
        if (await add(value(e))) form.reset();
      }}>
        <input required name="value" autoComplete="off" spellCheck={false} maxLength={400} aria-label="Link from your other computer"
          placeholder="Paste the link from your other computer" disabled={busy} />
        <button className="sq" disabled={busy}>{busy ? "Connecting…" : "Connect to a computer"}</button>
      </form>}
      {(error || known?.error) && <p role="alert">{error || known?.error}</p>}
      <p className="muted mt-3!">Each computer keeps its own threads and files. A public relay may pass the encrypted traffic and cannot read it.</p>
    </>
  );
}

/** One call at a time, its answer kept and its refusal said. */
function useAsk<T>() {
  const [data, set] = useState<T>();
  const [busy, hold] = useState(false);
  const [error, fail] = useState("");
  const failed = (e: unknown) => fail(reason(e));
  const ask = (call: Promise<T>) => {
    hold(true);
    fail("");
    return call.then((next) => (set(next), true), (e) => (failed(e), false)).finally(() => hold(false));
  };
  return { data, set, busy, error, failed, ask };
}

function Computers({ devices }: { devices?: Devices }) {
  const { data, set, busy, error, failed, ask } = useAsk<KnownComputers>();
  useEffect(() => {
    const read = (check: boolean) => rpc("computers.list", { check }).then(set, failed);
    void read(true);
    const off = subscribe("computers://changed", () => void read(false));
    // Each one is asked again when the person comes back to the list. A window onto it reports by itself.
    const back = () => void read(true);
    window.addEventListener("focus", back);
    return () => { off(); window.removeEventListener("focus", back); };
  }, []);
  return <ComputersView devices={devices} known={data} busy={busy} error={error}
    confirm={(key, digits) => void ask(rpc("computers.confirm", { key, digits }))}
    cancel={() => void ask(rpc("computers.cancel"))}
    add={(link) => ask(rpc("computers.add", { link }))}
    open={(key) => void window.nova.openComputer?.(key).catch(failed)}
    rename={(key, name) => void ask(rpc("computers.rename", { key, name }))}
    forget={(key) => void ask(rpc("computers.forget", { key }))} />;
}

export default function PhoneSettings() {
  const { data: status, set, busy, error, failed, ask } = useAsk<PhoneStatus>();
  const [copied, mark] = useState(false);
  const [always, setAlways] = useState(false);
  useEffect(() => { void rpc("keep_awake").then(setAlways, failed); }, []);
  useEffect(() => {
    const read = () => rpc("phone.status").then(set, failed);
    void read();
    const off = subscribe("phone://changed", () => void read());
    // The code is only good while it is on screen.
    return () => { off(); void rpc("phone.code_close").catch(() => {}); };
  }, []);
  const until = status?.code?.until_ms;
  // The clock starts with the code, so its first reading may be older than the code.
  const now = Math.max(useNow(!!until), Date.now());
  useEffect(() => mark(false), [until]);
  return <>
    <PhoneView separateComputers status={status} now={now} busy={busy} error={error} copied={copied}
      answer={(key, yes) => void ask(rpc("phone.answer", { key, yes }))}
      connect={(role) => void ask(rpc("phone.code", { role }))}
      copy={(link) => void navigator.clipboard.writeText(link).then(() => mark(true))}
      turn={(on) => void ask(rpc("phone.set", { on }))}
      forget={(key) => void ask(rpc("phone.forget", { key }))} />
    <Computers devices={status?.devices} />
    <section className="group">
      <Row title="Always while plugged in" note="Normally Nova keeps this computer awake only during work or a waiting question on mains power. Closing the lid still puts it to sleep.">
        <Toggle name="Always while plugged in" checked={always} change={() => void rpc("keep_awake_set", { on: !always }).then(() => setAlways(!always), failed)} />
      </Row>
    </section>
  </>;
}
