// wrangler.toml as the Deploy to Cloudflare button reads it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

/** A top-level key's raw value: the lines before the first [table], comments ignored. */
function topLevel(toml, key) {
  for (const line of toml.split("\n")) {
    const l = line.replace(/#.*/, "").trim();
    if (l.startsWith("[")) return undefined;
    const m = l.match(/^([\w-]+)\s*=\s*(.+)$/);
    if (m && m[1] === key) return m[2].trim();
  }
  return undefined;
}

test("the Worker gets its workers.dev address: the button deploys with no URL otherwise", () => {
  assert.equal(topLevel('name = "x"\n[vars]\nworkers_dev = true\n', "workers_dev"), undefined, "control: a table's key is not top-level");
  assert.equal(topLevel('# workers_dev = true\nname = "x"\n', "workers_dev"), undefined, "control: a comment is not a key");
  const toml = readFileSync(new URL("../wrangler.toml", import.meta.url), "utf8");
  assert.equal(topLevel(toml, "name"), '"nova-connect"', "control: the parser reads this file");
  assert.equal(topLevel(toml, "workers_dev"), "true");
});
