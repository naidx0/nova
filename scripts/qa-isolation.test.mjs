// Run: node --test scripts/qa-isolation.test.mjs
// A test, QA or drive path that starts the app or seqd must give it a data folder of its own: a fake claude answers into whatever
// store the process opened, and an unset SEQUENCE_DATA is the person's own ~/.sequence. On Windows APPDATA and USERPROFILE do not
// move the app's chat store either; only the debug hook (SEQUENCE_DEBUG_PROFILE) does. The real tree is scanned, then planted
// scripts show the scan can fail (positive controls) and pass (negative controls).
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCANNED = ["scripts", "tests", "tools"];
const SKIP = new Set(["node_modules", "target", "dist", ".git", "gen", "binaries", "fake-bins"]);

// A process launch whose line names the app or seqd: spawn-like calls, PowerShell's Start-Process and `& $App`, and the wrappers that
// take the binary first (`sh(SEQD, ...)`, `timed(SEQD, ...)`).
const LAUNCH = /\b(?:spawn|spawnSync|execFile|execFileSync|execSync|exec)\s*\(|Start-Process|&\s*\$(?:App|Seqd)\b|^[^\n$]*\"?\$\{?(?:SEQD|APP)\b|\b(?:sh|timed|run|runProcess|launch)\(\s*(?:SEQD|seqd|EXE|exe|APP|app)\s*,/gm;
const TARGET = /sequence-next|\bseqd(?:\.exe)?\b|\bSEQD\b|\bSEQ_SEQD\b|\bEXE\b|(?<![\w.])exe\b|\$App\b|\$Seqd\b/;
// What gives a run a folder of its own: the data folder, the store path, the debug hook's profile, or a driver that sets them.
const DATA_DIR = /SEQUENCE_DATA|SEQUENCE_DB|--data\b|SEQUENCE_DEBUG_PROFILE|\bdrive\.mjs|\breal-cdp\.mjs/;
const HOOK = /SEQUENCE_DEBUG_PROFILE|\bdrive\.mjs|\breal-cdp\.mjs/;
// A throwaway profile that moves APPDATA and nothing else.
const MOVES_APPDATA = /\bAPPDATA\s*[=:]/;

/** Files that start the app or seqd but are not a test or QA run of it; each says why, and must still be one (no stale entries). */
const EXEMPT = {
  "scripts/batch.mjs": "finds seqd and records ticket results in the orchestrator's ticket store; it runs no agent",
  "scripts/release-local.sh": "builds seqd and the app and packs them into archives; it never runs either",
};

const code = (t) => t.replace(/\/\*[\s\S]*?\*\//g, "").replace(/<#[\s\S]*?#>/g, "").replace(/^\s*(?:\/\/|#).*$/gm, "").replace(/(^|\s)\/\/\s.*$/gm, "$1");

function files(root) {
  const out = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      if (SKIP.has(e.name)) continue;
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (/\.(mjs|js|cjs|sh|ps1|cmd)$/.test(e.name)) out.push(p);
    }
  };
  for (const d of SCANNED) if (fs.existsSync(path.join(root, d))) walk(path.join(root, d));
  return out.map((f) => path.relative(root, f).split(path.sep).join("/")).sort();
}

/** The first line of `text` that starts the app or seqd, or null. */
export function launchLine(text) {
  const t = code(text);
  for (const m of t.matchAll(LAUNCH)) {
    const line = t.slice(m.index).split("\n")[0];
    if (TARGET.test(line)) return line.trim().slice(0, 110);
  }
  return null;
}

/** Every file under `root` that starts the app or seqd, and what is wrong with how. */
export function scan(root, exempt = {}) {
  const launchers = [], problems = [];
  for (const f of files(root)) {
    const text = fs.readFileSync(path.join(root, f), "utf8");
    const line = launchLine(text);
    if (!line) continue;
    launchers.push(f);
    const t = code(text);
    if (f in exempt) { if (DATA_DIR.test(t)) problems.push(`${f} is exempt (${exempt[f]}) but sets a data dir: drop the entry`); continue; }
    if (!DATA_DIR.test(t)) problems.push(`${f} starts the app or seqd with no data dir (${line}): set SEQUENCE_DATA to a throwaway folder, or SEQUENCE_DEBUG_PROFILE for the app`);
    else if (MOVES_APPDATA.test(t) && !HOOK.test(t)) problems.push(`${f} moves APPDATA but not the chat store: Windows gives the app its known folder, so set SEQUENCE_DEBUG_PROFILE (the debug hook) too`);
  }
  for (const f of Object.keys(exempt)) if (!launchers.includes(f)) problems.push(`${f} is exempt but no longer starts the app or seqd: drop the entry`);
  return { launchers, problems };
}

// QA_ISOLATION_ROOT scans another tree (an export of an older commit) to show what this check would have flagged there.
test("every script that starts the app or seqd gives it a data dir of its own", () => {
  const { launchers, problems } = scan(process.env.QA_ISOLATION_ROOT ?? ROOT, EXEMPT);
  assert.ok(launchers.length >= 5, `the scan found ${launchers.length} launchers; its patterns no longer match the scripts`);
  assert.deepEqual(problems, []);
  // Derived, not listed: the drivers every lane uses are among what was found.
  for (const f of ["scripts/measure-footprint.ps1", "scripts/core-captures.sh"]) assert.ok(launchers.includes(f), `${f} was not recognised as a launcher`);
});

// ---------------------------------------------------------------- planted scripts

function plant(files) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "qa-isolation-"));
  for (const [f, text] of Object.entries(files)) { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), text); }
  return dir;
}
const check = (files, exempt) => { const dir = plant(files); try { return scan(dir, exempt); } finally { fs.rmSync(dir, { recursive: true, force: true }); } };

const WITH_FAKES = `import { spawn } from "node:child_process";
const env = { ...process.env, PATH: ["tests/fixtures/fake-bins", process.env.PATH].join(";") };
spawn(exe, [], { env, windowsHide: true });
`;

test("a planted script that starts the app with fakes on PATH and no data dir is refused; the same with a data dir passes", () => {
  const bad = check({ "scripts/qa-planted.mjs": WITH_FAKES });
  assert.equal(bad.problems.length, 1, bad.problems.join("\n"));
  assert.match(bad.problems[0], /qa-planted\.mjs starts the app or seqd with no data dir/);
  const good = check({ "scripts/qa-planted.mjs": WITH_FAKES.replace("{ ...process.env,", "{ ...process.env, SEQUENCE_DATA: tmp,") });
  assert.deepEqual(good.problems, []);
  assert.deepEqual(good.launchers, ["scripts/qa-planted.mjs"], "it was seen as a launcher, not skipped");
});

test("the launch shapes the scripts use are all seen: seqd by name, a wrapper that takes the binary, PowerShell's Start-Process", () => {
  const miss = (f, text) => check({ [f]: text }).problems;
  assert.equal(miss("scripts/a.mjs", `execFileSync(seqd, ["usage", "summary"]);`).length, 1);
  assert.equal(miss("scripts/b.mjs", `const r = sh(SEQD, ["run", py]);`).length, 1);
  assert.equal(miss("scripts/c.mjs", `spawnSync("C:/x/seqd.exe", ["accounts", "list"]);`).length, 1);
  assert.equal(miss("scripts/d.ps1", `$proc = Start-Process -FilePath $App -PassThru`).length, 1);
  assert.equal(miss("scripts/e.sh", `"$SEQD" accounts list >/dev/null`).length, 1, "a shell script that runs $SEQD");
  assert.equal(miss("scripts/e.sh", `D="--data $W/data"
"$SEQD" accounts list $D`).length, 0, "negative control: with --data");
  assert.equal(miss("scripts/f.mjs", `spawnSync("powershell.exe", ["-File", "x.ps1"]);`).length, 0, "negative control: not the app");
  assert.equal(miss("scripts/g.mjs", `spawnSync("git", ["status"]);`).length, 0, "negative control: not the app");
});

test("a comment that names SEQUENCE_DATA is not a data dir", () => {
  const r = check({ "scripts/qa-planted.mjs": `// SEQUENCE_DATA is set by the caller\n/* SEQUENCE_DB too */\n${WITH_FAKES}` });
  assert.equal(r.problems.length, 1, r.problems.join("\n"));
});

test("a throwaway APPDATA is not enough on its own: the chat store needs the debug hook", () => {
  const moved = `const env = { ...process.env, APPDATA: a, USERPROFILE: h, SEQUENCE_DATA: d };\nspawn(exe, [], { env, windowsHide: true });\n`;
  const r = check({ "scripts/qa-planted.mjs": moved });
  assert.equal(r.problems.length, 1, r.problems.join("\n"));
  assert.match(r.problems[0], /moves APPDATA but not the chat store/);
  assert.deepEqual(check({ "scripts/qa-planted.mjs": moved.replace("SEQUENCE_DATA: d", "SEQUENCE_DATA: d, SEQUENCE_DEBUG_PROFILE: p") }).problems, []);
  const ps = `$env:APPDATA = $a\n$env:SEQUENCE_DATA = $d\nStart-Process -FilePath $App\n`;
  assert.equal(check({ "scripts/qa-planted.ps1": ps }).problems.length, 1);
  assert.deepEqual(check({ "scripts/qa-planted.ps1": `${ps}$env:SEQUENCE_DEBUG_PROFILE = $p\n` }).problems, []);
});

test("an exemption must still be a launcher without a data dir", () => {
  const exempt = { "scripts/qa-planted.mjs": "reason" };
  assert.deepEqual(check({ "scripts/qa-planted.mjs": WITH_FAKES }, exempt).problems, [], "exempt and a launcher");
  assert.match(check({ "scripts/qa-planted.mjs": WITH_FAKES.replace("{ ...process.env,", "{ SEQUENCE_DATA: d,") }, exempt).problems[0], /drop the entry/, "now sets a data dir");
  assert.match(check({ "scripts/qa-planted.mjs": "console.log(1);\n" }, exempt).problems[0], /no longer starts/, "no longer a launcher");
});

// ---------------------------------------------------------------- the paths the scan cannot see into

const read = (f) => fs.readFileSync(path.join(ROOT, f), "utf8");

test("the guards are wired into seqd and the gate", () => {
  // F3: seqd gets its data folder from fakeguard::data_dir, which runs the same check inside; either call wires the guard.
  assert.match(read("crates/daemon/src/cli.rs"), /fakeguard::(check_data|data_dir)\(/, "seqd checks the default data folder before using it");
  assert.match(read("scripts/verify.mjs"), /env\.SEQUENCE_DATA = throwawayData\(\)/, "every gate step runs on a throwaway data dir");
});
