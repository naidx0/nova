// Serves the Worker on a local port for another process's end-to-end test:
//   node test/serve.mjs <persistDir>
// prints `READY http://127.0.0.1:<port>` once listening, and stops when stdin closes or on SIGTERM/SIGINT.
// TTL_MS, MAX_ITEMS, MAX_BYTES, MAX_PER_SENDER, MAX_ITEM_BYTES, DROPS_PER_MIN, AT_SKEW_MS and OWNER pass through
// from the environment as Worker variables.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { Miniflare } from "miniflare";

const dir = process.argv[2];
if (!dir) {
  console.error("usage: node test/serve.mjs <persistDir>");
  process.exit(2);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const compat = readFileSync(join(root, "wrangler.toml"), "utf8").match(/compatibility_date = "([\d-]+)"/)[1];
const VARS = ["TTL_MS", "MAX_ITEMS", "MAX_BYTES", "MAX_PER_SENDER", "MAX_ITEM_BYTES", "DROPS_PER_MIN", "AT_SKEW_MS", "OWNER"];
const bindings = Object.fromEntries(VARS.filter((k) => process.env[k] !== undefined).map((k) => [k, process.env[k]]));

const mf = new Miniflare({
  name: "sequence-mailbox",
  modules: true,
  modulesRoot: root,
  scriptPath: join(root, "worker.js"),
  compatibilityDate: compat,
  durableObjects: {
    MAILBOX: { className: "Mailbox", useSQLite: true },
    ROOT: { className: "Root", useSQLite: true },
  },
  durableObjectsPersist: resolve(dir),
  bindings,
  // No request properties from the internet (Miniflare would fetch cf.json): the tests stay offline.
  cf: false,
  host: "127.0.0.1",
  port: 0,
});

let stopping = false;
async function stop() {
  if (stopping) return;
  stopping = true;
  await mf.dispose();
  process.exit(0);
}
// Miniflare's own signal hook kills workerd and exits 130/143 without awaiting dispose(); this one replaces it.
for (const sig of ["SIGTERM", "SIGINT"]) {
  process.removeAllListeners(sig);
  process.on(sig, stop);
}
process.stdin.on("end", stop);
process.stdin.on("close", stop);
process.stdin.resume();

const url = await mf.ready;
process.stdout.write(`READY http://127.0.0.1:${url.port}\n`);
