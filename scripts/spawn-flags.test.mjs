// Run: node --test scripts/spawn-flags.test.mjs
// Every child process a script starts asks Windows for no console window (docs/VERIFICATION.md, "Why windows flash"):
// a child_process call carries `windowsHide: true` in its own options, and a PowerShell Start-Process says -NoNewWindow or
// -WindowStyle. The Rust side has the same rule in crates/seq-guards/tests/windows_spawn_flags.rs.
import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SKIP = new Set(["node_modules", "dist", "target", ".git"]);
const CALLS = ["spawn", "spawnSync", "exec", "execSync", "execFile", "execFileSync", "fork"];

function files(dir, exts, out = []) {
  let names = [];
  try { names = readdirSync(dir); } catch { return out; }
  for (const n of names) {
    if (SKIP.has(n)) continue;
    const p = join(dir, n);
    if (statSync(p).isDirectory()) files(p, exts, out);
    else if (exts.some((e) => n.endsWith(e))) out.push(p);
  }
  return out;
}

/** The text of the call that opens at `i` (the index of its "("), to the matching ")"; strings are skipped. */
function callText(src, i) {
  let depth = 0, q = null;
  for (let j = i; j < src.length; j++) {
    const c = src[j];
    if (q) { if (c === "\\") j++; else if (c === q) q = null; continue; }
    if (c === '"' || c === "'" || c === "`") q = c;
    else if (c === "(") depth++;
    else if (c === ")" && --depth === 0) return src.slice(i, j + 1);
  }
  return src.slice(i);
}

/** child_process calls in a JS source without windowsHide: [{ line, call }]. Only names imported from child_process count. */
export function unhiddenJs(src) {
  const names = new Set();
  for (const m of src.matchAll(/import\s*\{([^}]*)\}\s*from\s*["'](?:node:)?child_process["']/g))
    for (const part of m[1].split(",")) { const [name, alias] = part.trim().split(/\s+as\s+/); if (CALLS.includes(name)) names.add(alias ?? name); }
  for (const m of src.matchAll(/(?:const|let|var)\s*\{([^}]*)\}\s*=\s*require\(\s*["'](?:node:)?child_process["']\s*\)/g))
    for (const part of m[1].split(",")) { const [name, alias] = part.trim().split(/\s*:\s*/); if (CALLS.includes(name)) names.add(alias ?? name); }
  for (const m of src.matchAll(/import\s+\*\s+as\s+(\w+)\s+from\s*["'](?:node:)?child_process["']/g)) for (const c of CALLS) names.add(`${m[1]}.${c}`);
  const out = [];
  for (const name of names) {
    const re = new RegExp(`(?<![\\w.$])${name.replace(".", "\\.")}\\s*\\(`, "g");
    for (const m of src.matchAll(re)) {
      const call = callText(src, m.index + m[0].length - 1);
      if (!/\bwindowsHide\s*:\s*true\b/.test(call)) out.push({ line: src.slice(0, m.index).split("\n").length, call: `${name}${call.slice(0, 60)}` });
    }
  }
  return out;
}

/** Start-Process lines in a PowerShell source without -NoNewWindow or -WindowStyle. Comment lines are skipped. */
export function unhiddenPs(src) {
  return src.split(/\r?\n/).map((l, i) => ({ line: i + 1, text: l.trim() }))
    .filter((x) => !x.text.startsWith("#") && /\bStart-Process\b/i.test(x.text) && !/-NoNewWindow\b|-WindowStyle\b/i.test(x.text));
}

test("the scanner finds a planted omission and passes a hidden spawn", () => {
  const head = 'import { spawn, execFileSync as run } from "node:child_process";\n';
  assert.equal(unhiddenJs(head + 'spawn("cargo", ["test"], { stdio: "inherit" });').length, 1, "positive control");
  assert.equal(unhiddenJs(head + 'run("git", ["status"]);').length, 1, "an aliased import");
  assert.equal(unhiddenJs(head + 'spawn("cargo", ["test"], { windowsHide: true, stdio: ["ignore", "pipe", "pipe"] });').length, 0, "negative control");
  assert.equal(unhiddenJs('const exec = (js) => js;\nexec("not a process");').length, 0, "a local helper named exec");
  assert.equal(unhiddenJs('const { spawnSync } = require("child_process");\nspawnSync("x", [")"], {});').length, 1, "require, a paren in a string");
  assert.equal(unhiddenPs("$p = Start-Process -FilePath $Exe -PassThru").length, 1, "PowerShell positive control");
  assert.equal(unhiddenPs("$p = Start-Process -FilePath $Exe -PassThru -NoNewWindow\n# Start-Process in a comment").length, 0, "PowerShell negative control");
});

test("every script spawn asks for no console window", () => {
  const js = [join(root, "scripts"), join(root, "tools")].flatMap((d) => files(d, [".mjs", ".js", ".cjs"]));
  const ps = files(join(root, "scripts"), [".ps1"]);
  const bad = [];
  let sites = 0;
  for (const f of js) {
    const src = readFileSync(f, "utf8");
    if (!/child_process/.test(src) || f.endsWith("spawn-flags.test.mjs")) continue;
    sites++;
    for (const x of unhiddenJs(src)) bad.push(`${relative(root, f).replaceAll("\\", "/")}:${x.line}: ${x.call}`);
  }
  for (const f of ps) for (const x of unhiddenPs(readFileSync(f, "utf8"))) bad.push(`${relative(root, f).replaceAll("\\", "/")}:${x.line}: ${x.text}`);
  assert.deepEqual(bad, [], "add windowsHide: true (or -NoNewWindow / -WindowStyle for Start-Process)");
  // The set comes from the tree; it must at least see the scripts we know start processes.
  assert.ok(sites >= 4, `only ${sites} scripts use child_process`);
});
