// Customize > Connectors: the Add server sheet (a command or an address, its variables or headers, Test connection) and
// the Import sheet (the servers other apps on this computer already list, previewed before anything is added). Loaded
// only when the person opens one, so the launch chunk never carries it.
import { useEffect, useRef, useState } from "react";
import { call, rpc, type Data, type Spec } from "./api";
import { Check, Plus, Ring, X } from "./icons";
import "./connector_sheets.css";

export type Pair = { key: string; value: string };
export type Draft = { name: string; kind: "stdio" | "http"; command: string; url: string; env: Pair[]; headers: Pair[] };
type Tried = { tools?: string[]; error?: string | null; sign_in?: boolean };

export const mcp = {
  test: (request: ReturnType<typeof toRequest>) => rpc("connector_try", request),
};

const why = (e: unknown) =>
  (e instanceof Error ? e.message : String(e)).replace(/^Error invoking remote method 'rpc': (?:Error: )?/, "");
const MAX_NAME = 40;
const MAX_VALUES = 16;
const REFRESH_KEY = "authorization-refresh";

/** A pasted command line as the command and its arguments: split on spaces, a quoted part kept whole (backslashes are
 * kept, so a Windows path reads as written). */
export function splitCommand(line: string): string[] {
  const out: string[] = [];
  let part = "",
    quote = "",
    open = false;
  for (const ch of line.trim()) {
    if (quote) {
      if (ch === quote) quote = "";
      else part += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      open = true;
    } else if (/\s/.test(ch)) {
      if (part || open) out.push(part);
      part = "";
      open = false;
    } else part += ch;
  }
  if (part || open) out.push(part);
  return out;
}

const filled = (pairs: Pair[]) => pairs.filter((p) => p.key.trim() || p.value);
const own = (d: Draft) => filled(d.kind === "stdio" ? d.env : d.headers);

/** Why the app would refuse this draft (the checks of `connectors::validate`), or null when it would take it. */
export function checkDraft(d: Draft, taken: string[]): string | null {
  const name = d.name.trim();
  if (!name || [...name].length > MAX_NAME) return "Give the server a name of 1 to " + MAX_NAME + " characters.";
  if (taken.some((t) => t.toLowerCase() === name.toLowerCase())) return "A server with that name is already in your connectors.";
  if (d.kind === "stdio" && !splitCommand(d.command).length) return "Enter the command that starts the server.";
  if (d.kind === "http") {
    const u = d.url.trim();
    const local = ["http://localhost", "http://127.0.0.1", "http://[::1]"].some((l) => u.startsWith(l));
    if (!(u.startsWith("https://") && u.length > 8) && !local)
      return "The address must start with https:// (or http://localhost for a server on this computer).";
  }
  const pairs = own(d);
  const what = d.kind === "stdio" ? "variable" : "header";
  if (pairs.length > MAX_VALUES) return "At most " + MAX_VALUES + " values per server.";
  const seen = new Map<string, string>();
  for (const p of pairs) {
    const key = p.key.trim();
    if (!/^[A-Za-z0-9_-]{1,64}$/.test(key)) return `"${key}" is not a ${what} name (letters, digits, - and _).`;
    if (key.toLowerCase() === REFRESH_KEY)
      return key + " is where the app keeps a sign-in's refresh token; give the " + what + " another name.";
    const first = seen.get(key.toLowerCase());
    if (first) return first + " is listed twice.";
    seen.set(key.toLowerCase(), key);
    if (!p.value) return "Enter a value for " + key + ".";
  }
  return null;
}

/** The draft as `connector_try` and `mcp` take it: the command split, and only the rows of its own kind, as secrets. */
export function toRequest(d: Draft) {
  const [command = "", ...args] = d.kind === "stdio" ? splitCommand(d.command) : [];
  return {
    draft: { name: d.name.trim(), kind: d.kind, command, args, url: d.kind === "http" ? d.url.trim() : "" },
    secrets: own(d).map((p) => ({ key: p.key.trim(), place: d.kind === "stdio" ? ("env" as const) : ("header" as const), value: p.value })),
  };
}

/** Test connection: the checks first (a bad draft never reaches the app), then the server asked for its tools. */
export async function testDraft(d: Draft, taken: string[]): Promise<Tried> {
  const problem = checkDraft(d, taken);
  if (problem) return { error: problem };
  try {
    return await mcp.test(toRequest(d));
  } catch (e) {
    return { error: why(e) };
  }
}

function Pairs({ title, noun, rows, set }: { title: string; noun: string; rows: Pair[]; set: (rows: Pair[]) => void }) {
  const edit = (i: number, p: Partial<Pair>) => set(rows.map((r, j) => (j === i ? { ...r, ...p } : r)));
  return (
    <fieldset className="connPairs">
      <legend>{title}</legend>
      {rows.map((r, i) => (
        <div className="connPair" key={i}>
          <input aria-label={noun + " name"} className="mono" placeholder="NAME" value={r.key} autoComplete="off" spellCheck={false}
            onChange={(e) => edit(i, { key: e.target.value })} />
          <input aria-label={noun + " value"} type="password" placeholder="Value" value={r.value} autoComplete="off"
            onChange={(e) => edit(i, { value: e.target.value })} />
          <button type="button" className="sq ghost" title={"Remove " + noun.toLowerCase()} onClick={() => set(rows.filter((_, j) => j !== i))}>
            <X />
          </button>
        </div>
      ))}
      <button type="button" className="sq row" onClick={() => set([...rows, { key: "", value: "" }])}>
        <Plus /> Add {noun.toLowerCase()}
      </button>
    </fieldset>
  );
}

function Sheet({ label, close, busy, children, onSubmit }: {
  label: string; close: () => void; busy: boolean; children: React.ReactNode; onSubmit: (e: React.FormEvent<HTMLFormElement>) => void;
}) {
  useEffect(() => {
    const escape = (e: KeyboardEvent) => e.key === "Escape" && !busy && close();
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [busy]);
  return (
    <div className="mask" style={{ justifyItems: "end" }} onMouseDown={(e) => e.target === e.currentTarget && !busy && close()}>
      <form className="dialog enter connSheet" role="dialog" aria-modal="true" aria-label={label} onSubmit={onSubmit} noValidate>
        <div className="line">
          <h2>{label}</h2>
          <button type="button" className="sq ghost" title="Close" disabled={busy} onClick={close}>
            <X />
          </button>
        </div>
        {children}
      </form>
    </div>
  );
}

/** The Add server sheet, starting with `name` (a catalogue row's own setup passes its name). `taken` is the names
 * already in use. */
export function AddServer({ name = "", taken, close, added }: {
  name?: string; taken: string[]; close: () => void; added: (name: string) => void;
}) {
  const [d, set] = useState<Draft>({ name, kind: "stdio", command: "", url: "", env: [], headers: [] });
  const [tried, record] = useState<Tried>();
  const [testing, test] = useState(false);
  const [saving, save] = useState(false);
  const [problem, report] = useState("");
  // Each test and each edit takes the next number: an answer is shown only while its test is the last thing done.
  const last = useRef(0);
  const edit = (p: Partial<Draft>) => {
    last.current++;
    set({ ...d, ...p });
    record(undefined);
    report("");
  };
  const stdio = d.kind === "stdio";
  const plain = !stdio && d.url.trim().startsWith("http://");
  async function check() {
    const mine = ++last.current;
    test(true);
    record(undefined);
    report("");
    const got = await testDraft(d, taken);
    if (mine === last.current) {
      if (plain && got.sign_in && !d.headers.length) set({ ...d, headers: [{ key: "", value: "" }] });
      record(got);
    }
    test(false);
  }
  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const bad = checkDraft(d, taken);
    if (bad) return report(bad);
    save(true);
    try {
      const { draft, secrets } = toRequest(d);
      await call("mcp", { ...draft, secrets });
      added(draft.name);
    } catch (err) {
      report(why(err));
    } finally {
      save(false);
    }
  }
  const busy = testing || saving;
  return (
    <Sheet label="Add MCP server" close={close} busy={busy} onSubmit={submit}>
      <p>Run a server on this computer with a command, or reach one at its address.</p>
      <label>
        Name
        <input name="name" autoFocus autoComplete="off" value={d.name} onChange={(e) => edit({ name: e.target.value })} />
      </label>
      <span className="seg connKind" role="group" aria-label="How it runs">
        <button type="button" aria-pressed={stdio} onClick={() => edit({ kind: "stdio" })}>Command</button>
        <button type="button" aria-pressed={!stdio} onClick={() => edit({ kind: "http" })}>URL</button>
      </span>
      {stdio ? (
        <label>
          Command
          <input name="command" className="mono" spellCheck={false} autoComplete="off" placeholder="npx -y @modelcontextprotocol/server-everything"
            value={d.command} onChange={(e) => edit({ command: e.target.value })} />
          <small className="muted">The whole command line. Put a part with spaces in quotes.</small>
        </label>
      ) : (
        <label>
          Server URL
          <input name="url" type="url" className="mono" spellCheck={false} autoComplete="off" placeholder="https://"
            value={d.url} onChange={(e) => edit({ url: e.target.value })} />
          {!plain && <small className="muted">A server that signs in from the browser offers Sign in once it is added.</small>}
        </label>
      )}
      {stdio ? (
        <Pairs title="Environment variables" noun="Variable" rows={d.env} set={(env) => edit({ env })} />
      ) : (
        <Pairs title="Headers" noun="Header" rows={d.headers} set={(headers) => edit({ headers })} />
      )}
      <small className="muted">Values are kept in this computer's credential store, never in a file.</small>
      <Result plain={plain} tried={tried} testing={testing} />
      {problem && <p className="red" role="alert">{problem}</p>}
      <div className="connActions">
        <button type="button" className="sq" disabled={busy} onClick={check}>Test connection</button>
        <button className="sq solid" disabled={busy}>{saving ? "Adding" : "Add server"}</button>
      </div>
    </Sheet>
  );
}

/** How a server starts, shown only when the person asks: its whole command line or address, read now (from the
 * credential store, or the other app's file) and kept nowhere. */
export function ShowCommand({ ask, lineClass = "mono muted" }: { ask: () => Promise<Spec>; lineClass?: string }) {
  const [line, setLine] = useState<string | null>(null);
  const [problem, report] = useState("");
  if (line !== null) {
    return (
      <span className="connShown">
        <span className={lineClass + " connLine"}>{line}</span>
        <button type="button" className="link connShow" onClick={() => setLine(null)}>Hide</button>
      </span>
    );
  }
  return (
    <span>
      <button type="button" className="link connShow" onClick={() =>
        ask().then((s) => setLine(s.url || [s.command, ...(s.args || [])].join(" ")), (e) => report(why(e)))}>
        Show command
      </button>
      {problem && <span className="red"> {problem}</span>}
    </span>
  );
}

/** A saved address's headers, for a server that wants a key and cannot sign in (plain http): kept in place of the ones
 * it had, the row's id and who has it unchanged. */
export function SetHeaders({ c: row, close, saved }: { c: Data; close: () => void; saved: () => void }) {
  const [c] = useState(row);
  const [rows, set] = useState<Pair[]>([{ key: "", value: "" }]);
  const [busy, work] = useState(false);
  const [problem, report] = useState("");
  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const bad = checkDraft({ name: c.name, kind: "http", command: "", url: c.host || "", env: [], headers: rows }, []);
    if (bad) return report(bad);
    const pairs = filled(rows);
    if (!pairs.length) return report("Enter the header the server wants.");
    work(true);
    try {
      const secrets = pairs.map((p) => ({ key: p.key.trim(), place: "header" as const, value: p.value }));
      await rpc("connector_headers", { id: c.id, launch_rev: c.launch_rev || "", instance: c.instance ?? null, secrets });
      saved();
    } catch (err) {
      report(why(err));
    } finally {
      work(false);
    }
  }
  return (
    <Sheet label={"Headers for " + c.name} close={close} busy={busy} onSubmit={submit}>
      <p>Its server wants a sign-in, and sign-in needs https. Give it the header it takes instead, such as its API key.</p>
      <span className="mono muted truncate">{c.host}</span>
      <Pairs title="Headers" noun="Header" rows={rows} set={(next) => (set(next), report(""))} />
      <small className="muted">Values are kept in this computer's credential store, never in a file.</small>
      {problem && <p className="red" role="alert">{problem}</p>}
      <div className="connActions">
        <button type="button" className="sq" disabled={busy} onClick={close}>Cancel</button>
        <button className="sq solid" disabled={busy}>{busy ? "Saving" : "Save headers"}</button>
      </div>
    </Sheet>
  );
}

function Result({ tried, testing, plain }: { plain: boolean; tried?: Tried; testing: boolean }) {
  if (testing)
    return (
      <p className="connResult" role="status">
        <Ring /> Starting the server and asking for its tools
      </p>
    );
  if (!tried) return null;
  if (tried.sign_in)
    return (
      <p className="connResult NeedsYou" role="status">
        {plain
          ? "This server needs a header. Enter its name and value above, then test again."
          : "This server asks you to sign in. Add it, then choose Sign in on its row."}
      </p>
    );
  if (tried.error) return <p className="connResult red" role="alert">{tried.error}</p>;
  const tools = tried.tools || [];
  return (
    <div className="connResult" role="status">
      <p className="green">
        <Check /> Connected, {tools.length} {tools.length === 1 ? "tool" : "tools"}
      </p>
      {tools.length > 0 && (
        <ul className="connTools mono">
          {tools.slice(0, 24).map((t) => <li key={t}>{t}</li>)}
          {tools.length > 24 && <li>{tools.length - 24} more</li>}
        </ul>
      )}
    </div>
  );
}

export type Plan = { key: string; place: string; keep: "store" | "env" | "enter"; var?: string };
export type Found = { name: string; kind?: string; program?: string; host?: string; secrets: Plan[]; skip?: string | null; digest: string };
export type Scan = { source: string; label: string; path?: string; found: boolean; error?: string | null; servers: Found[] };
type Values = Record<string, Record<string, string>>;
const pick = (source: string, f: Found) => source + "/" + f.digest;

/** Every server a scan offers (no reason to leave it out), bound to its source and reviewed digest. */
export function importable(scans: Scan[], previous?: Set<string>): Set<string> {
  const offered = scans.flatMap((s) => s.servers.filter((f) => !f.skip && f.digest).map((f) => pick(s.source, f)));
  return new Set(previous ? offered.filter((key) => previous.has(key)) : offered);
}

/** The first value a picked server still needs entered, in words, or null when every one is there. */
export function missingValue(scans: Scan[], picked: Set<string>, values: Values): string | null {
  for (const s of scans)
    for (const f of s.servers)
      if (!f.skip && picked.has(pick(s.source, f)))
        for (const p of f.secrets)
          if (p.keep === "enter" && !values[pick(s.source, f)]?.[p.key])
            return "Enter " + p.key + " for " + f.name + ", or leave " + f.name + " out.";
  return null;
}

function planText(p: Plan, label: string) {
  if (p.keep === "store") return p.var ? "from " + p.var + " in this app's environment" : "copied";
  if (p.keep === "env") return "read from the environment when the server runs";
  if (p.var) return p.var + " is not set in this app's environment";
  return "not copied from " + label + ". Enter the " + (p.place === "env" ? "environment variable" : "header") + " value.";
}

/** The Import sheet: what other apps' config files list, each server with how its values would be kept. */
export function ImportServers({ close, imported }: { close: () => void; imported: (names: string[]) => void }) {
  const [scans, load] = useState<Scan[]>();
  const [failed, fail] = useState("");
  const [picked, choose] = useState<Set<string>>(new Set());
  const [values, type] = useState<Values>({});
  const [everyone, share] = useState(true);
  const [busy, work] = useState(false);
  const [problem, report] = useState("");
  const scan = (initial = false) =>
    rpc("connectors_import_scan")
      .then((s) => {
        const list = s as Scan[];
        load(list);
        choose((old) => importable(list, initial ? undefined : old));
      })
      .catch((e) => fail(why(e)));
  useEffect(() => void scan(true), []);
  const toggle = (key: string) => {
    const next = new Set(picked);
    if (!next.delete(key)) next.add(key);
    choose(next);
    report("");
  };
  const enter = (entry: string, key: string, value: string) => {
    type({ ...values, [entry]: { ...values[entry], [key]: value } });
    report("");
  };
  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const missing = missingValue(scans || [], picked, values);
    if (missing) return report(missing);
    work(true);
    const added: string[] = [],
      left: string[] = [];
    try {
      for (const s of scans || []) {
        const chosen = s.servers.filter((f) => !f.skip && picked.has(pick(s.source, f)));
        if (!chosen.length) continue;
        // Each goes with the digest of the entry shown here: one changed since is left out, to be looked at again.
        const names = chosen.map((f) => f.name);
        const digests = Object.fromEntries(chosen.map((f) => [f.name, f.digest]));
        const entered = Object.fromEntries(chosen.flatMap((f) => {
          const row = values[pick(s.source, f)];
          return row ? [[f.name, row]] : [];
        }));
        const got = await rpc("connectors_import", { source: s.source, names, digests, values: entered, agents: everyone ? ["agents"] : [] });
        // Retire submitted entries even if the rescan fails or a later source throws.
        const submitted = new Set(chosen.map((f) => pick(s.source, f)));
        type((old) => Object.fromEntries(Object.entries(old).filter(([key]) => !submitted.has(key))));
        choose((old) => new Set([...old].filter((key) => !submitted.has(key))));
        added.push(...(got.added || []).map((c: Data) => c.name));
        for (const x of got.skipped || []) {
          const reason = x.reason.startsWith("It changed since you looked.")
            ? "This server changed since you looked. Review it again."
            : x.reason;
          left.push(x.name + ": " + reason);
        }
      }
      // What was added now reads as already in the connectors; what was left says why.
      if (left.length) {
        report("Left out " + left.join(" "));
        await scan();
      } else imported(added);
    } catch (err) {
      report(why(err));
    } finally {
      work(false);
    }
  }
  const present = (scans || []).filter((s) => s.found);
  const absent = (scans || []).filter((s) => !s.found).map((s) => s.label);
  return (
    <Sheet label="Import MCP servers" close={close} busy={busy} onSubmit={submit}>
      <p>The servers other apps on this computer already use. Their files are only read, never changed.</p>
      {!scans && !failed && (
        <p className="connResult" role="status">
          <Ring /> Looking for config files
        </p>
      )}
      {failed && <p className="red" role="alert">{failed}</p>}
      {scans && !present.length && <p>No config files found{absent.length ? " for " + absent.join(", ") : ""}.</p>}
      {present.map((s) => (
        <section className="connSource" key={s.source} aria-label={s.label}>
          <h3>{s.label}</h3>
          {s.error && <p className="red">{s.error}</p>}
          {!s.error && !s.servers.length && <p>Lists no servers.</p>}
          {s.servers.map((f, i) => {
            // A name can come twice (the copy is skipped): `key` picks the one that can go, the row is its own.
            const key = pick(s.source, f);
            const on = picked.has(key);
            const where = f.kind === "http" ? f.host : f.program;
            return (
              <div className="connFound" key={key + ":" + i} data-skip={f.skip ? "" : undefined}>
                <label className="connPick">
                  <input type="checkbox" checked={on && !f.skip} disabled={!!f.skip || busy} onChange={() => toggle(key)} />
                  <b>{f.name}</b>
                </label>
                <span className="mono muted truncate">{where}</span>
                {!f.skip && <ShowCommand ask={() => rpc("connectors_import_show", { source: s.source, name: f.name, digest: f.digest })} />}
                {f.skip && <span className="muted">{f.skip}</span>}
                {!f.skip && f.secrets.map((p) =>
                  p.keep === "enter" ? (
                    <label className="connEnter" key={p.key}>
                      <span><span className="mono">{p.key}</span> <span className="muted">{planText(p, s.label)}</span></span>
                      <input type="password" aria-label={p.key + " for " + f.name} placeholder="Enter it to import" autoComplete="off" disabled={!on || busy}
                        value={values[key]?.[p.key] || ""} onChange={(e) => enter(key, p.key, e.target.value)} />
                    </label>
                  ) : (
                    <span className="muted" key={p.key}><span className="mono">{p.key}</span> {planText(p, s.label)}</span>
                  ),
                )}
              </div>
            );
          })}
        </section>
      ))}
      {present.length > 0 && absent.length > 0 && <small className="muted">Not on this computer: {absent.join(", ")}.</small>}
      {present.length > 0 && (
        <label className="connPick">
          <input type="checkbox" checked={everyone} disabled={busy} onChange={() => share(!everyone)} />
          Turn them on for every agent
        </label>
      )}
      {problem && <p className="red" role="alert">{problem}</p>}
      <div className="connActions">
        <button type="button" className="sq" disabled={busy} onClick={close}>Cancel</button>
        <button className="sq solid" disabled={busy || !picked.size || !scans}>
          {busy ? "Importing" : picked.size ? "Import " + picked.size : "Import"}
        </button>
      </div>
    </Sheet>
  );
}
