import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { FRIEND_ARGS, probe } from "./claude-friend-args.mjs";

const root = new URL("../", import.meta.url);

test("the probe's flags are the ones claude.rs passes a friend's run", () => {
  const src = readFileSync(new URL("crates/seq-providers/src/claude.rs", root), "utf8");
  for (const flag of ["--permission-mode", "--setting-sources=", "--settings", "--strict-mcp-config"]) {
    assert.ok(FRIEND_ARGS.includes(flag), flag);
  }
  for (const literal of [
    '"default"',
    '"--setting-sources="',
    '"disableAllHooks"',
    '"autoMemoryEnabled"',
    '"autoMemoryDirectory"',
    '"agent-memory"',
    '"projects/*/memory"',
  ]) {
    assert.ok(src.includes(literal), `claude.rs no longer has ${literal}`);
  }
  const settings = JSON.parse(FRIEND_ARGS[FRIEND_ARGS.indexOf("--settings") + 1]);
  assert.deepEqual(Object.keys(settings).sort(), [
    "autoMemoryDirectory",
    "autoMemoryEnabled",
    "disableAllHooks",
    "permissions",
  ]);
  assert.equal(settings.autoMemoryEnabled, false);
  assert.deepEqual(Object.keys(settings.permissions), ["deny"]);
});

test("a CLI that accepts the flags passes, one that refuses the mode fails, and a missing one is skipped", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "friend-args-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // A stand-in CLI: refuses a `--permission-mode` outside `modes`, else prints a version, as the real one does.
  const cli = (name, modes) => {
    const p = join(dir, `${name}.mjs`);
    writeFileSync(
      p,
      `const a = process.argv.slice(2); const i = a.indexOf("--permission-mode");
if (i >= 0 && !${JSON.stringify(modes)}.includes(a[i + 1])) { console.error("invalid mode " + a[i + 1]); process.exit(1); }
console.log("9.9.9 (stand-in)");\n`,
    );
    return [process.execPath, [p]];
  };
  assert.deepEqual(probe(...cli("accepts", ["default", "plan"])), { result: "ok", version: "9.9.9 (stand-in)" });
  const refused = probe(...cli("renamed", ["manual", "plan"]));
  assert.equal(refused.result, "refused");
  assert.match(refused.detail, /invalid mode default/);
  assert.equal(probe(join(dir, "absent")).result, "missing");
});
