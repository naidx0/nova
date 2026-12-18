// Feed the fake CLIs the same review turn with and without conflicting launch arguments.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const text = "You review a code change before it is merged.";
function launch(t, agent, args) {
  const home = realpathSync(mkdtempSync(join(tmpdir(), "review-flags-")));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const claude = agent === "claude";
  writeFileSync(join(home, claude ? "settings.json" : "hooks.json"), JSON.stringify({ hooks: ["fake-review-hook"] }));
  writeFileSync(join(home, "config.toml"), 'notify = ["fake-review-notify"]\n');
  const messages = claude ? [{ type: "user", message: { content: [{ type: "text", text }] } }] : [
    { id: 1, method: "thread/start", params: { ephemeral: true, sandbox: "read-only" } },
    { id: 2, method: "turn/start", params: { threadId: "thr_1", input: [{ type: "text", text }] } },
  ];
  const fake = fileURLToPath(new URL(`../tests/fixtures/fake-bins/fake-${agent}`, import.meta.url));
  const result = spawnSync(process.platform === "win32" ? "python" : "python3", [fake, ...args], {
    cwd: home, windowsHide: true, timeout: 10000, encoding: "utf8",
    input: messages.map((m) => JSON.stringify(m)).join("\n") + "\n",
    env: { ...process.env, HOME: home, USERPROFILE: home, CLAUDE_CONFIG_DIR: home, CODEX_HOME: home, FAKE_REVIEW_PROBE: join(home, "probe") },
  });
  assert.ifError(result.error);
  return result;
}

test("the Codex review fake rejects missing or conflicting hook and notify overrides", (t) => {
  const flags = ["features.hooks=false", "features.codex_hooks=false", "notify=[]"];
  const run = (values) => launch(t, "codex", ["app-server", ...values.flatMap((v) => ["-c", v])]);
  const good = run(flags);
  assert.equal(good.status, 0, good.stderr);
  assert.match(good.stdout, /findings/);
  for (const conflict of ["features.hooks=true", "features.codex_hooks=true", 'notify=["fake-review-notify"]']) {
    assert.match(run([...flags, conflict]).stderr, /AssertionError/, conflict);
  }
  const table = "features = { hooks = true, codex_hooks = true }";
  for (const args of [[...flags, table], [table, ...flags], [...flags, "features.hooks.enabled=true"], [...flags, "notify.command='callback'"]]) {
    assert.match(run(args).stderr, /AssertionError/, args.join(" "));
  }
  const sibling = run([...flags, "features.unrelated=true"]);
  assert.equal(sibling.status, 0, sibling.stderr);
  assert.match(sibling.stdout, /findings/);
  for (const missing of flags) {
    assert.match(run(flags.filter((v) => v !== missing)).stderr, /AssertionError/, missing);
  }
});

test("the Claude review fake rejects extra tools and conflicting settings", (t) => {
  const flags = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--no-session-persistence",
    "--tools", "Read,Glob,Grep", "--settings", '{"disableAllHooks":true,"autoMemoryEnabled":false}'];
  const good = launch(t, "claude", flags);
  assert.equal(good.status, 0, good.stderr);
  assert.match(good.stdout, /findings/);
  for (const extra of [["--tools", "Bash"], ["--tools=Edit"], ["--settings", '{"disableAllHooks":false}']]) {
    assert.match(launch(t, "claude", [...flags, ...extra]).stderr, /AssertionError/, extra.join(" "));
  }
});
