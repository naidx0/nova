#!/usr/bin/env node
// Checks that the installed `claude` accepts the flags a friend's run starts with (crates/seq-providers/src/claude.rs
// `transport_args_for`). The CLI validates its options before it prints `--version`, so a renamed permission mode or
// setting source fails here with no prompt, no account and no network. Skips (exit 0) when no `claude` is installed.
// Usage: node scripts/claude-friend-args.mjs [--claude PATH]
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** A friend's run's flags, as `transport_args_for` passes them (each a single token). */
export const FRIEND_ARGS = [
  "--permission-mode",
  "default",
  "--setting-sources=",
  "--settings",
  JSON.stringify({
    disableAllHooks: true,
    autoMemoryEnabled: false,
    autoMemoryDirectory: join(tmpdir(), "nova-friend-memory", "probe"),
    permissions: { deny: ["Read(//probe/.claude/agent-memory/**)", "Edit(//probe/.claude/projects/*/memory/**)"] },
  }),
  "--strict-mcp-config",
];

/** Runs `bin` (after `pre`, its own leading arguments) with the friend's flags: "ok", "missing", or the CLI's refusal.
 * No shell, so the settings JSON reaches the CLI whole (on Windows, the native `claude.exe`). */
export function probe(bin, pre = []) {
  const r = spawnSync(bin, [...pre, ...FRIEND_ARGS, "--version"], { encoding: "utf8", windowsHide: true });
  if (r.error?.code === "ENOENT") return { result: "missing" };
  if (r.status === 0) return { result: "ok", version: r.stdout.trim() };
  return { result: "refused", detail: `${r.stderr}${r.stdout}`.trim() };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const i = process.argv.indexOf("--claude");
  const bin = i > 0 ? process.argv[i + 1] : "claude";
  const r = probe(bin);
  if (r.result === "missing") {
    console.log(`skipped: no ${bin} installed`);
  } else if (r.result === "ok") {
    console.log(`ok: ${r.version} accepts a friend's run's flags`);
  } else {
    console.error(`refused: ${r.detail}`);
    process.exit(1);
  }
}
