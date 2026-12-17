// Builders Toolkit: a configured connector's tools beside the chosen tool's schema, its arguments and a live run.
// Loaded only when the person opens it from Connectors, so the launch chunk never carries it.
import { useEffect, useState } from "react";
import { rpc, type Data, type McpTool, type McpToolRun } from "./api";
import { Play, Ring, X } from "./icons";
import "./mcp_inspector.css";

export const mcp = {
  inspect: (id: string) => rpc("mcp_inspect_tools", { id }),
  run: (id: string, tool: string, args: Data) => rpc("mcp_test_tool", { id, tool, arguments: args }),
};

type Listing = { tools?: McpTool[]; error?: string };
type Result = McpToolRun | { error: string };

const why = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** A starting JSON for a tool's arguments: each required property, at its default or an empty value of its type. */
export function skeleton(schema: Data): string {
  const props: Data = schema?.properties ?? {};
  const required: string[] = Array.isArray(schema?.required) ? schema.required : [];
  const empty: Data = { number: 0, integer: 0, boolean: false, array: [], object: {} };
  const out: Data = {};
  for (const key of required) out[key] = props[key]?.default ?? empty[props[key]?.type] ?? "";
  return JSON.stringify(out, null, 2);
}

/** What the person typed, as a tool's arguments (a JSON object), or why it is not one. Blank is no arguments. */
export function parseArguments(text: string): { value: Data } | { error: string } {
  if (!text.trim()) return { value: {} };
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return { error: "Arguments are not valid JSON." };
  }
  if (value && typeof value === "object" && !Array.isArray(value)) return { value: value as Data };
  return { error: "Arguments must be a JSON object." };
}

/** Run `tool` on connector `id` with the typed arguments. Arguments that do not parse never leave the page. */
export async function runTool(id: string, tool: string, text: string): Promise<Result> {
  const args = parseArguments(text);
  if ("error" in args) return args;
  try {
    return await mcp.run(id, tool, args.value);
  } catch (e) {
    return { error: why(e) };
  }
}

/** Which run may still show its result: only the newest, and only while its tool is the one picked. */
export function runGuard() {
  let newest = 0;
  let picked: string | undefined;
  return {
    /** The person picked `name` (or nothing): every run before this is stale. */
    pick(name?: string) {
      picked = name;
      newest++;
    },
    /** A run of `name` begins: whether it is still current when it lands. */
    start(name: string) {
      const mine = ++newest;
      return () => mine === newest && picked === name;
    },
  };
}
export type RunGuard = ReturnType<typeof runGuard>;

/** Run `tool` and hand its result to `show` only if it is still current when it lands; whether it was shown. */
export async function runCurrent(
  guard: RunGuard,
  id: string,
  tool: string,
  text: string,
  show: (result: Result) => void,
): Promise<boolean> {
  const current = guard.start(tool);
  const got = await runTool(id, tool, text);
  if (!current()) return false;
  show(got);
  return true;
}

export function InspectorView({
  name,
  listing,
  tool,
  args,
  running,
  result,
  edit,
  pick,
  run,
  retry,
  close,
}: {
  name: string;
  listing: Listing;
  tool?: McpTool;
  args: string;
  running: boolean;
  result?: Result;
  edit: (text: string) => void;
  pick: (tool: McpTool) => void;
  run: () => void;
  retry: () => void;
  close: () => void;
}) {
  const failure = result && ("ok" in result ? (result.ok ? "" : result.error || "The tool failed.") : result.error);
  return (
    <div className="dialog mcpInspector enter" role="dialog" aria-modal="true" aria-label={name + " tools"}>
      <div className="line">
        <h2 className="grow">{name}</h2>
        <button type="button" title="Close" aria-label="Close" onClick={close}>
          <X />
        </button>
      </div>
      {listing.error ? (
        <div className="state">
          <p role="alert">{listing.error}</p>
          <button type="button" className="sq" onClick={retry}>
            Try again
          </button>
        </div>
      ) : !listing.tools ? (
        <p className="state meta">
          <Ring />
          Reading tools
        </p>
      ) : !listing.tools.length ? (
        <p className="state meta">This server lists no tools.</p>
      ) : (
        <div className="cols">
          <nav className="tools" aria-label="Tools">
            {listing.tools.map((t) => (
              <button type="button" key={t.name} aria-pressed={t.name === tool?.name} onClick={() => pick(t)}>
                {t.name}
              </button>
            ))}
          </nav>
          {tool && (
            <section className="tool">
              <h3>{tool.name}</h3>
              {tool.description && <p>{tool.description}</p>}
              <span className="label">Input schema</span>
              <pre aria-label="Input schema">{JSON.stringify(tool.inputSchema, null, 2)}</pre>
              <span className="label">Arguments</span>
              <textarea
                aria-label="Arguments"
                spellCheck={false}
                value={args}
                onChange={(e) => edit(e.currentTarget.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !running) run();
                }}
              />
              <div className="line">
                <button type="button" className="sq solid" disabled={running} onClick={run}>
                  {running ? <Ring /> : <Play />}
                  {running ? "Running" : "Run"}
                </button>
                {result && "ms" in result && (
                  <span className="meta">
                    <span>{(result.ok ? "Done in " : "Failed in ") + result.ms + " ms"}</span>
                    {result.truncated && <span>Output cut short</span>}
                  </span>
                )}
              </div>
              {failure && <p role="alert">{failure}</p>}
              {result && "output" in result && result.output && <pre aria-label="Output">{result.output}</pre>}
            </section>
          )}
        </div>
      )}
    </div>
  );
}

/** The inspector for `connector`, over the Connectors page until closed. */
export function McpInspector({ connector, close }: { connector: { id: string; name: string }; close: () => void }) {
  const [listing, list] = useState<Listing>({});
  const [reads, reread] = useState(0);
  const [tool, choose] = useState<McpTool>();
  const [args, edit] = useState("{}");
  const [result, show] = useState<Result>();
  const [running, working] = useState(false);
  const [guard] = useState(runGuard);
  const pick = (t?: McpTool) => {
    guard.pick(t?.name);
    working(false);
    choose(t);
    edit(t ? skeleton(t.inputSchema) : "{}");
    show(undefined);
  };
  useEffect(() => {
    let live = true;
    list({});
    mcp.inspect(connector.id).then(
      (got) => {
        if (!live) return;
        list({ tools: got.tools });
        pick(got.tools[0]);
      },
      (e) => live && list({ error: why(e) }),
    );
    return () => {
      live = false;
    };
  }, [connector.id, reads]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [close]);
  async function run() {
    if (!tool || running) return;
    working(true);
    show(undefined);
    if (await runCurrent(guard, connector.id, tool.name, args, show)) working(false);
  }
  return (
    <div
      className="mask"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <InspectorView
        name={connector.name}
        listing={listing}
        tool={tool}
        args={args}
        running={running}
        result={result}
        edit={edit}
        pick={pick}
        run={run}
        retry={() => reread((n) => n + 1)}
        close={close}
      />
    </div>
  );
}
