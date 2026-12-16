// The Plugins page: each installed plugin, whether it is on and for which agents, its switch, a live check of its
// tools and the tool inspector, then the shipped catalog. A plugin is a connector with a `plugin` block, so its tools
// are read and run through the same `mcp_inspect_tools` the Connectors page uses.
import { lazy, Suspense, useEffect, useState } from "react";
import { call, label, reason, rpc, type Data, type Plugin, type Provider } from "./api";
import { Package, Ring } from "./icons";
import "./plugins.css";

const McpInspector = lazy(() => import("./mcp_inspector").then((m) => ({ default: m.McpInspector })));

export const plugin = {
  switch: (id: string, provider: string, enabled: boolean) => rpc("switch", { id, provider, enabled }),
  tools: (id: string) => rpc("mcp_inspect_tools", { id }),
};

export type Check = { checking: true } | { tools: string[] } | { error: string };
export type RowState = { busy?: boolean; note?: string; error?: string; check?: Check };
export type CatalogEntry = { id: string; name: string; url: string; note: string };

const nameOf = (p: Plugin) => p.name || p.id;
const onFor = (p: Plugin, id: string) => p.providers[id] ?? p.all_agents ?? false;

/** Whether `p` is on: for `provider` when one is picked, otherwise for any agent at all. */
export function isOn(p: Plugin, provider?: string) {
  return provider ? onFor(p, provider) : !!p.all_agents || Object.values(p.providers).some(Boolean);
}

/** The agents `p` is on for, by name: every agent, or each one it names. */
export function reach(p: Plugin, providers: Provider[]): string[] {
  const ids = [...new Set([...providers.map((x) => x.id), ...Object.keys(p.providers)])];
  if (p.all_agents && ids.every((id) => onFor(p, id))) return ["All agents"];
  return ids.filter((id) => onFor(p, id)).map((id) => providers.find((x) => x.id === id)?.name || label(id));
}

/** Turn `p` on or off for `provider`, or for every agent when none is picked; what was done, or why it was not. */
export async function flip(p: Plugin, provider?: string): Promise<{ note: string } | { error: string }> {
  const on = isOn(p, provider);
  const name = nameOf(p);
  try {
    await plugin.switch(p.id, provider || "agents", !on);
  } catch (e) {
    return { error: `Couldn't ${on ? "disable" : "enable"} ${name}: ${reason(e)}` };
  }
  const who = provider ? " for " + label(provider) : on ? "" : " for all agents";
  return { note: (on ? "Disabled " : "Enabled ") + name + who };
}

/** Start the plugin's server and read its tools, as an agent would. */
export async function check(id: string): Promise<Check> {
  try {
    return { tools: (await plugin.tools(id)).tools.map((t) => t.name) };
  } catch (e) {
    return { error: reason(e) };
  }
}

export function checkLine(c: { tools: string[] }) {
  const n = c.tools.length;
  return n ? `OK: ${n} tool${n === 1 ? "" : "s"}` : "OK: no tools";
}

export function PluginRow({
  p,
  provider,
  providers,
  state,
  toggle,
  check,
  inspect,
  uninstall,
}: {
  p: Plugin;
  provider?: string;
  providers: Provider[];
  state: RowState;
  toggle: () => void;
  check: () => void;
  inspect: () => void;
  uninstall: () => void;
}) {
  const on = isOn(p, provider);
  const name = nameOf(p);
  const where = reach(p, providers);
  const c = state.check;
  const checking = !!c && "checking" in c;
  return (
    <div className="line toolRow pluginRow">
      <span className="min-w-0 grow">
        <Package />
        <span className="min-w-0">
          <b className="block truncate font-medium!">{name}</b>
          <p className="truncate" title={p.description}>
            {p.description || [label(p.plugin.kind || "tool"), p.plugin.version].filter(Boolean).join(" / ")}
          </p>
          <span className="pluginTags">
            <em data-on={on}>{on ? "Enabled" : "Disabled"}</em>
            {where.length > 0 && (
              <ul aria-label={name + " is on for"}>
                {where.map((w) => (
                  <li key={w}>{w}</li>
                ))}
              </ul>
            )}
          </span>
          {state.note && <p role="status">{state.note}</p>}
          {state.error && <p role="alert">{state.error}</p>}
          {c && "tools" in c && (
            <>
              <p role="status" className="ok">{checkLine(c)}</p>
              {c.tools.length > 0 && (
                <ul className="pluginTools" aria-label={name + " tools"}>
                  {c.tools.map((t) => (
                    <li key={t}>{t}</li>
                  ))}
                </ul>
              )}
            </>
          )}
          {c && "error" in c && <p role="alert">{c.error}</p>}
        </span>
      </span>
      <button type="button" aria-label={"Check " + name} disabled={checking} onClick={check}>
        {checking && <Ring />}
        {checking ? "Checking" : "Check"}
      </button>
      <button type="button" aria-label={"Inspect " + name + " tools"} onClick={inspect}>
        Inspect
      </button>
      <button type="button" onClick={uninstall}>
        Uninstall
      </button>
      <button
        type="button"
        role="switch"
        aria-label={name + (provider ? " for " + label(provider) : " for all agents")}
        aria-checked={on}
        aria-busy={!!state.busy}
        disabled={state.busy}
        onClick={toggle}
      >
        <i />
      </button>
    </div>
  );
}

export function CatalogList({
  entries,
  installed,
  preview,
  busy,
}: {
  entries: CatalogEntry[];
  installed: Plugin[];
  preview: (id: string) => void;
  busy: string;
}) {
  if (!entries.length) return null;
  return (
    <>
      <h3>Available from catalog</h3>
      {entries.map((e) => (
        <div key={e.id} className="line toolRow pluginRow">
          <span className="min-w-0 grow">
            <Package />
            <span className="min-w-0">
              <b className="block truncate font-medium!">{e.name}</b>
              <p className="truncate" title={e.note}>{e.note}</p>
            </span>
          </span>
          {installed.some((p) => p.plugin.id === e.id) ? (
            <span className="pluginTags">
              <em data-on>Installed</em>
            </span>
          ) : (
            <button type="button" aria-label={"Preview " + e.name} disabled={!!busy} onClick={() => preview(e.id)}>
              {busy === e.id && <Ring />}
              Preview
            </button>
          )}
        </div>
      ))}
    </>
  );
}

/** The whole page. `open` shows a plugin's review (`Review plugin`) or asks to uninstall one (`Uninstall plugin`). */
export function Plugins({
  plugins,
  providers,
  provider,
  note,
  refresh,
  open,
}: {
  plugins?: Plugin[];
  providers: Provider[];
  provider?: string;
  note: string;
  refresh: () => void;
  open: (form: "Review plugin" | "Uninstall plugin", review: Data) => void;
}) {
  const [rows, setRows] = useState<Record<string, RowState>>({});
  const [inspecting, inspect] = useState<{ id: string; name: string }>();
  const [catalog, setCatalog] = useState<CatalogEntry[]>([]);
  const [reviewing, setReviewing] = useState("");
  const [error, fail] = useState("");
  const patch = (id: string, s: RowState) => setRows((all) => ({ ...all, [id]: { ...all[id], ...s } }));
  useEffect(() => {
    rpc("plugin_catalog").then(setCatalog, () => setCatalog([]));
  }, []);
  async function review(source: { path: string } | { catalog: string }) {
    fail("");
    setReviewing("catalog" in source ? source.catalog : "path");
    try {
      open("Review plugin", { ...source, ...(await call("review", source)) });
    } catch (e) {
      fail("Couldn't read this plugin: " + reason(e));
    } finally {
      setReviewing("");
    }
  }
  return (
    <>
      <div className="line">
        <h2>Plugins</h2>
        <button
          className="pill"
          disabled={!!reviewing}
          onClick={async () => {
            const path = await window.nova.folder(false);
            if (path) await review({ path });
          }}
        >
          <Package />
          Review local plugin
        </button>
      </div>
      {note && <p role="status">{note}</p>}
      {error && <p role="alert" className="pluginAlert">{error}</p>}
      {plugins?.length === 0 && <p>No plugins installed.</p>}
      {plugins?.map((p) => (
        <PluginRow
          key={p.id}
          p={p}
          provider={provider}
          providers={providers}
          state={rows[p.id] || {}}
          toggle={async () => {
            patch(p.id, { busy: true, note: "", error: "" });
            const done = await flip(p, provider);
            patch(p.id, { busy: false, note: "", error: "", ...done });
            if ("note" in done) refresh();
          }}
          check={async () => {
            patch(p.id, { check: { checking: true } });
            patch(p.id, { check: await check(p.id) });
          }}
          inspect={() => inspect({ id: p.id, name: nameOf(p) })}
          uninstall={() => open("Uninstall plugin", p)}
        />
      ))}
      <CatalogList
        entries={catalog}
        installed={plugins || []}
        busy={reviewing}
        preview={(id) => review({ catalog: id })}
      />
      {inspecting && (
        <Suspense fallback={null}>
          <McpInspector connector={inspecting} close={() => inspect(undefined)} />
        </Suspense>
      )}
    </>
  );
}
