#!/usr/bin/env node
// verify-nova: launch the real Nova desktop app in a throwaway world, drive it with a step script, keep the evidence.
// SKILL.md beside this file says when and how to use each command. Node 18+, no dependencies.
//
//   node .claude/skills/verify-nova/verify-nova.mjs build                 the app with the `shot` feature, and seqd beside it
//   node .claude/skills/verify-nova/verify-nova.mjs doctor [<run>]        read-only: is this build (and this run) worth driving?
//   node .claude/skills/verify-nova/verify-nova.mjs launch <script.txt> [--run <name>] [--reply <file>|--echo] [--seed <folder>]
//                                                         [--first-run] [--env K=V]... [--ready-timeout <s>]
//   node .claude/skills/verify-nova/verify-nova.mjs wait <run> [--timeout <s>]   until the script quits; collects the evidence
//   node .claude/skills/verify-nova/verify-nova.mjs cleanup <run>         stops what the run started, removes its world, keeps evidence
//   node .claude/skills/verify-nova/verify-nova.mjs run <script.txt> [launch options] [--timeout <s>]   all of the above in order
//   node .claude/skills/verify-nova/verify-nova.mjs list                  this checkout's runs and their state
//   node .claude/skills/verify-nova/verify-nova.mjs pair <a.txt> <b.txt> [<c.txt>] [launch options] [--timeout <s>]
//                                                         two computers linked (by a fake GitHub account or a code), offline;
//                                                         a third script runs a third computer on the same relay
//
// Every run lives in <root>/<run>/: world/ (profile, data, home, fake CLIs; removed by cleanup) and evidence/ (kept).
// <root> is $VERIFY_NOVA_ROOT, else target/verify-nova in this checkout. Exit 0 ok, 1 a check or step failed,
// 2 usage, 9 the build lock ($NOVA_BUILD_LOCK) is held by someone else.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const WIN = process.platform === "win32";
const EXE = WIN ? ".exe" : "";
const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..");
const ROOT = path.resolve(process.env.VERIFY_NOVA_ROOT || path.join(REPO, "target", "verify-nova"));
const APP = path.join(REPO, "native", "target", "debug", `sequence${EXE}`);
const SEQD = path.join(REPO, "native", "target", "debug", `seqd${EXE}`);
// A paired run's relay on this machine, with a root made for the run (crates/seq-peer/examples/local_relay).
const RELAY = path.join(REPO, "target", "debug", "examples", `local_relay${EXE}`);
const FAKES = path.join(REPO, "tests", "fixtures", "fake-bins");
// [command, server file]: on the run's PATH, so Add MCP server can name them (fake-gmail-mcp: a made-up mailbox).
const FAKE_SERVERS = [["fake-gmail-mcp", "gmail.mjs"]];
const CLIS = ["claude", "codex"];
// [command, fake]: an ACP agent the picker offers (Antigravity, the Google entry; Gemini CLI is never listed).
const ACP = [["agy", "fake-acp"]];
// The words a run's chat answers with while the fakes in this checkout have no shot mode (FAKE_SHOT): their default
// answer echoes the whole prompt and the fake's config folder, which no screenshot should show.
const NEUTRAL_REPLY = "Done. The header now stays put when the page scrolls, and the tests pass.";
const READY = /first_frame_ms_since_process_start=/;
// The name the app gives this computer in a run (Devices, Profile's Computers, the peer notices). Shots go to a public
// branch, so the real one never shows: the app reads COMPUTERNAME before the system's own name.
export const DEVICE_NAME = WIN ? "Desk PC" : process.platform === "darwin" ? "Studio Mac" : "Build Box";
// A paired run's second computer: another made-up name, so each window's Devices tells the two apart.
export const SECOND_NAME = WIN ? "Studio PC" : process.platform === "darwin" ? "Desk Mac" : "Spare Box";
// A trio's third computer (`pair a b c`): someone else's, so a chat between two people has its own name too.
export const THIRD_NAME = WIN ? "Home PC" : process.platform === "darwin" ? "Home Mac" : "Home Box";

const sh = (cmd, args, opts = {}) => spawnSync(cmd, args, { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 26, ...opts });
const say = (s) => console.log(s);
const die = (s, code = 1) => { console.error(s); process.exit(code); };
const exists = (p) => { try { fs.accessSync(p); return true; } catch { return false; } };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const head = () => sh("git", ["-C", REPO, "rev-parse", "HEAD"]).stdout.trim();

function opts(argv) {
  const o = { _: [], env: [] };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--env") o.env.push(argv[++i]);
    else if (["--run", "--reply", "--seed", "--timeout", "--ready-timeout"].includes(a)) o[a.slice(2).replace("-t", "T")] = argv[++i];
    else if (a === "--echo") o.echo = true;
    else if (a === "--first-run") o.firstRun = true;
    else if (a.startsWith("--")) die(`unknown option ${a}`, 2);
    else o._.push(a);
  }
  return o;
}

// ---------------------------------------------------------------- processes

/** The executable a live pid runs, or null when it is gone. */
function imageOf(pid) {
  if (!pid) return null;
  if (WIN) {
    const r = sh("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${pid} -ErrorAction SilentlyContinue).Path`]);
    return r.stdout.trim() || null;
  }
  const r = sh("ps", ["-o", "comm=", "-p", String(pid)]);
  return r.status === 0 ? r.stdout.trim() || null : null;
}
/** Cheap liveness for polling; `ours` also checks the pid still runs this build before anything is killed. */
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === "EPERM"; } };
const samePath = (a, b) => !!a && !!b && path.resolve(a).toLowerCase() === path.resolve(b).toLowerCase();
/** Whether `pid` is still the app this run started (a reused pid is someone else's process). */
const ours = (run) => { const img = imageOf(run.pid); return !!img && (samePath(img, run.exe) || (!WIN && img.endsWith(path.basename(run.exe)))); };

/** Live processes whose command line names `marker` (the run's world folder): what the run's app started. */
function startedUnder(marker) {
  const out = [];
  if (WIN) {
    const ps = `Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and $_.CommandLine.ToLower().Contains('${marker.toLowerCase().replace(/'/g, "''")}') } | ForEach-Object { "$($_.ProcessId)\`t$($_.CommandLine)" }`;
    for (const l of sh("powershell", ["-NoProfile", "-Command", ps]).stdout.split(/\r?\n/)) {
      const [pid, cmd] = l.split("\t");
      if (+pid && +pid !== process.pid && !/Get-CimInstance/.test(cmd ?? "")) out.push({ pid: +pid, cmd });
    }
  } else {
    for (const l of sh("ps", ["-axo", "pid=,command="]).stdout.split("\n")) {
      const m = /^\s*(\d+)\s+(.*)$/.exec(l);
      if (m && m[2].includes(marker) && +m[1] !== process.pid) out.push({ pid: +m[1], cmd: m[2] });
    }
  }
  return out;
}

function killTree(pid) {
  if (WIN) return sh("taskkill", ["/PID", String(pid), "/T", "/F"]).status === 0;
  try { process.kill(-pid, "SIGKILL"); return true; } catch { try { process.kill(pid, "SIGKILL"); return true; } catch { return false; } }
}

/** Listening TCP ports a pid owns (doctor's report; the driver itself needs none). */
function listening(pid) {
  if (WIN) {
    const r = sh("powershell", ["-NoProfile", "-Command", `(Get-NetTCPConnection -State Listen -OwningProcess ${pid} -ErrorAction SilentlyContinue | ForEach-Object { "$($_.LocalAddress):$($_.LocalPort)" }) -join ' '`]);
    return r.stdout.trim();
  }
  const r = sh("lsof", ["-nP", "-a", "-p", String(pid), "-iTCP", "-sTCP:LISTEN", "-Fn"]);
  return r.stdout.split("\n").filter((l) => l.startsWith("n")).map((l) => l.slice(1)).join(" ");
}

// ---------------------------------------------------------------- runs

const dirs = (name) => { const base = path.join(ROOT, name); return { base, world: path.join(base, "world"), evidence: path.join(base, "evidence") }; };
function readRun(name) {
  if (!name) die("which run? (`list` shows them)", 2);
  const f = path.join(dirs(name).evidence, "run.json");
  if (!exists(f)) die(`no run ${name} under ${ROOT}`, 2);
  return JSON.parse(fs.readFileSync(f, "utf8"));
}
const writeRun = (run) => fs.writeFileSync(path.join(run.evidence, "run.json"), JSON.stringify(run, null, 2) + "\n");
/** File `f` from byte `from` on, as text (`from` is a byte size, so the cut never lands inside a character). */
export const logSince = (f, from) => { try { return fs.readFileSync(f).subarray(from).toString("utf8"); } catch { return ""; } };
/** The app's log since this launch of the run began (`logFrom`: a `restart` line's launch reads only its own part). */
const logOf = (run) => logSince(path.join(run.evidence, "app.log"), run.logFrom ?? 0);

/** A script cut at its `restart` lines: one launch each, all on the same world, each ending in `quit`. */
export function segments(text) {
  const out = [[]];
  for (const line of text.split(/\r?\n/)) {
    if (line.trim() === "restart") out.push([]);
    else if (line.trim()) out.at(-1).push(line);
  }
  return out.map((lines) => (lines.at(-1)?.trim() === "quit" ? lines : [...lines, "quit"]).join("\n") + "\n");
}

/** Longer than the kit's longest motion (THEME 260 ms, a spring settled by 420 ms, docs/design/TOKENS.md). */
export const QUIET_MS = 500;
/** Each step `native/app/src/script.rs` parses, by what it does to a shot: `change` draws something new, `wait` draws a
 * fresh frame and pauses, `shot` takes one, `clock` pins or frees the motion clock, `none` draws nothing (`pick` hands the next file dialog its file, `quit`
 * ends the run). */
export const STEP_CLASS = {
  connect: "change", pilot: "change", work: "change", channel: "change", coding: "change", open: "change", type: "change",
  key: "change", send: "change", click: "change", rightclick: "change", hover: "change", press: "change", release: "change",
  theme: "change", chrome: "change", size: "change", window: "change", scroll: "change", relays: "change", github: "change",
  folder: "change", typefile: "change", waitfile: "none",
  wait: "wait", shot: "shot", clock: "clock", pick: "none", note: "none", quit: "none", workbench: "none",
};
/** The step words of the driver's `parse` (its top-level match arms). */
export const driverSteps = (src) => [...src.matchAll(/^ {12}"([a-z]+)" =>/gm)].map((m) => m[1]);

/** The shots in `text` taken under QUIET_MS of timed wait after the window last changed. A quiet window is drawn only
 * by a step, so such a shot is the first frame of the motion that change started. A change is a step that changes the
 * window, a `wait <selector>` (the element appearing starts its own motion) and `clock off`. While the clock is pinned
 * a shot is a chosen frame and a timed wait moves no motion. A launch's first frame is drawn before its first step.
 * Each line is read as the driver reads it: the word up to the first space, the rest trimmed. */
export function unsettledShots(text, name = "the script") {
  const bad = [];
  let since = Infinity, last = "", pinned = false;
  text.split(/\r?\n/).forEach((raw, i) => {
    const line = raw.trim();
    if (!line || line.startsWith("#")) return;
    if (line === "restart") { since = Infinity; pinned = false; return; }
    const cut = line.indexOf(" ");
    const [word, rest] = cut < 0 ? [line, ""] : [line.slice(0, cut), line.slice(cut + 1).trim()];
    const cls = STEP_CLASS[word];
    if (!cls) throw new Error(`${name} line ${i + 1}: ${word} is not a step the driver knows`);
    const timed = cls === "wait" && /^\d+$/.test(rest);
    if (cls === "change" || (cls === "wait" && !timed) || (cls === "clock" && rest === "off")) { since = 0; last = line; }
    if (cls === "clock") pinned = rest !== "off";
    else if (timed && !pinned) since += Number(rest);
    else if (cls === "shot" && !pinned && since < QUIET_MS) {
      bad.push({ line: i + 1, why: `${name} line ${i + 1}: add "wait ${QUIET_MS}" before "${line}", which comes ${since} ms after "${last}".` });
    }
  });
  return bad;
}

/** Exits 2 before anything starts when a script's shot would be an unsettled frame, naming each one. */
function settledOrDie(file) {
  if (!file || !exists(file)) die(`launch needs a script file (got ${file})`, 2);
  let bad;
  try { bad = unsettledShots(fs.readFileSync(file, "utf8"), path.basename(file)); } catch (e) { die(e.message, 2); }
  if (bad.length) die(bad.map((b) => b.why).join("\n"), 2);
}

/** The app started again on the run's world with `script` (the part after a `restart` line): its store, settings and
 * profile are the ones the last launch left. */
async function relaunch(run, script, o) {
  fs.writeFileSync(path.join(run.evidence, "script.txt"), script);
  const logFile = path.join(run.evidence, "app.log");
  run.logFrom = fs.statSync(logFile).size;
  const log = fs.openSync(logFile, "a");
  const child = spawn(APP, ["--startup-report"], { cwd: run.world, env: run.env, detached: true, windowsHide: true, stdio: ["ignore", log, log] });
  run.pid = child.pid;
  child.unref();
  writeRun(run);
  say(`relaunched ${run.run}: pid ${run.pid}`);
  const until = Date.now() + 1000 * Number(o.readyTimeout ?? 180);
  while (Date.now() < until) {
    if (READY.test(logOf(run))) return true;
    if (!alive(run.pid)) { say(tail(logOf(run))); return false; }
    await sleep(500);
  }
  return false;
}
const tail = (s, n = 15) => s.trim().split(/\r?\n/).slice(-n).join("\n");

let PY;
function python() {
  if (PY !== undefined) return PY;
  PY = null;
  for (const c of WIN ? ["python", "py"] : ["python3", "python"]) {
    const r = sh(c, ["-c", "import sys; print(sys.executable)"]);
    if (r.status === 0 && r.stdout.trim()) return (PY = r.stdout.trim());
  }
  return PY;
}

/** The fake gh's open pull request in the fixture repository (`gh pr list --json ...`, as the PRs station asks). */
const FIXTURE_PRS = [{ number: 12, title: "Keep the header in place on scroll", url: "https://github.com/example/atlas/pull/12", state: "OPEN", isDraft: false,
  mergeable: "MERGEABLE", updatedAt: "2026-12-10T09:00:00Z", author: { login: "ana" }, headRefName: "header-scroll", baseRefName: "main",
  reviewDecision: "REVIEW_REQUIRED", statusCheckRollup: [{ name: "build", status: "COMPLETED", conclusion: "SUCCESS" }, { name: "tests", status: "IN_PROGRESS", conclusion: "" }] }];

/** `notes/` and `drafts/` (plain folders), `atlas.git` (a bare repository with one commit carrying the fake gh's
 *  `.fake-gh/` rows) and `code/` (where a clone lands) under `f`. Returns git's folder, for the app's PATH. */
export function makeFixture(f) {
  for (const d of ["notes", "drafts", "code", "src/.fake-gh"]) fs.mkdirSync(path.join(f, d), { recursive: true });
  fs.writeFileSync(path.join(f, "notes", "ideas.md"), "# Ideas\n");
  fs.writeFileSync(path.join(f, "drafts", "launch.md"), "# Launch\n");
  const src = path.join(f, "src");
  fs.writeFileSync(path.join(src, "README.md"), "# atlas\n");
  fs.writeFileSync(path.join(src, ".fake-gh", "auth"), "ok\n");
  fs.writeFileSync(path.join(src, ".fake-gh", "pr-list.json"), JSON.stringify(FIXTURE_PRS));
  // Nothing from the caller's git config (hooks, signing, templates) reaches the fixture.
  const env = { ...process.env, GIT_CONFIG_GLOBAL: WIN ? "NUL" : "/dev/null", GIT_CONFIG_NOSYSTEM: "1" };
  const g = (args) => { const r = sh("git", args, { env }); if (r.status !== 0) die(`fixture: git ${args.join(" ")}: ${r.stderr}`); return r.stdout; };
  const id = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"];
  g(["-C", src, "-c", "init.defaultBranch=main", "init", "-q"]);
  g(["-C", src, "add", "-A"]);
  g(["-C", src, ...id, "commit", "-q", "-m", "Start atlas"]);
  g(["clone", "-q", "--bare", src, path.join(f, "atlas.git")]);
  fs.rmSync(src, { recursive: true, force: true });
  const where = sh(WIN ? "where" : "/bin/sh", WIN ? ["git"] : ["-c", "command -v git"]).stdout.split(/\r?\n/)[0].trim();
  return where ? path.dirname(where) : null;
}

/** A throwaway world for one run: the layout tests/fixtures' shot recipe uses, and the environment the app gets. */
export function makeWorld(run, o, script) {
  const { world, evidence } = run;
  for (const d of ["bin", "data", "Studio", "tmp", ...CLIS.map((c) => `home/.${c}`)]) fs.mkdirSync(path.join(world, d), { recursive: true });
  fs.mkdirSync(path.join(evidence, "shots"), { recursive: true });
  // Signed in, as the fakes' `auth status` reads it (a file's existence; there is no token anywhere).
  for (const c of CLIS) fs.writeFileSync(path.join(world, "home", `.${c}`, ".signed-in"), "");
  if (!o.firstRun) fs.writeFileSync(path.join(world, "data", "ui-settings.json"), '{"onboarded":true}');
  const py = python();
  if (!py) die("no python on PATH: the fake agent CLIs are Python scripts");
  const link = (c, fake) => {
    if (WIN) fs.writeFileSync(path.join(world, "bin", `${c}.cmd`), `@echo off\r\n"${py}" "${fake}" %*\r\n`);
    else fs.symlinkSync(fake, path.join(world, "bin", c));
  };
  for (const c of CLIS) link(c, path.join(FAKES, `fake-${c}`));
  for (const [c, fake] of ACP) link(c, path.join(FAKES, fake));
  // The fake MCP servers a journey adds on Tools by command name (tests/fixtures/fake-mcp), run by this node.
  for (const [name, file] of FAKE_SERVERS) {
    const js = path.join(REPO, "tests", "fixtures", "fake-mcp", file);
    const bin = path.join(world, "bin", WIN ? `${name}.cmd` : name);
    if (WIN) fs.writeFileSync(bin, `@echo off\r\n"${process.execPath}" "${js}" %*\r\n`);
    else fs.writeFileSync(bin, `#!/bin/sh\nexec "${process.execPath}" "${js}" "$@"\n`, { mode: 0o755 });
  }
  // --seed <folder>: its files in every folder a run's chat works in, so an answer can link to them: the default
  // folder of a DM or a New thread (Documents/Agent Work in the run's home) and the `coding` step's folder (code/).
  if (o.seed) {
    if (!exists(o.seed)) die(`no seed folder ${o.seed}`, 2);
    for (const to of [path.join(world, "home", "Documents", "Agent Work"), path.join(world, "code")]) fs.cpSync(o.seed, to, { recursive: true });
  }
  // $FIXTURE in a script: the workspace journeys' folders and bare repository, made in the run's temp (no network),
  // with git and the fake gh on the app's PATH. The driver reads the filled path.
  const text = fs.readFileSync(script, "utf8");
  let git = null;
  if (text.includes("$FIXTURE")) {
    const f = path.join(world, "tmp", "fixture");
    git = makeFixture(f);
    // The fake gh is a POSIX shell script: Windows runs have no gh, and the PRs station says so.
    if (!WIN) link("gh", path.join(FAKES, "fake-gh"));
    // A local clone ends before the next frame: the real git, with `clone` held for FAKE_GIT_CLONE_S (3) seconds
    // first, so the Clone sheet's Cloning step is drawn and can be shot.
    if (!WIN && git) fs.writeFileSync(path.join(world, "bin", "git"), `#!/bin/sh\nfor a in "$@"; do [ "$a" = clone ] && sleep "\${FAKE_GIT_CLONE_S:-3}" && break; done\nexec "${path.join(git, "git")}" "$@"\n`, { mode: 0o755 });
    fs.writeFileSync(path.join(evidence, "script.txt"), text.replaceAll("$FIXTURE", f));
  } else fs.copyFileSync(script, path.join(evidence, "script.txt"));
  const home = path.join(world, "home");
  const system = WIN ? [path.join(process.env.SystemRoot ?? "C:\\Windows", "System32"), process.env.SystemRoot ?? "C:\\Windows"] : ["/usr/bin", "/bin", "/usr/sbin", "/sbin"];
  if (git && !system.includes(git)) system.push(git);
  // Only what the app needs: nothing from the caller's environment can point it at a real home, account or token.
  const env = {
    HOME: home, USERPROFILE: home,
    PATH: [path.join(world, "bin"), path.dirname(py), ...system].join(path.delimiter),
    TMPDIR: path.join(world, "tmp"), TEMP: path.join(world, "tmp"), TMP: path.join(world, "tmp"),
    SEQUENCE_DEBUG_PROFILE: world, SEQUENCE_DATA: path.join(world, "data"),
    SEQUENCE_SCRIPT: path.join(evidence, "script.txt"), SEQUENCE_SCRIPT_OUT: path.join(evidence, "shots"),
    NOVA_CRASH_DIR: path.join(evidence, "crash"),
    // The desktop host never reads the releases feed in a run (desktop/main.cjs).
    NOVA_DISABLE_UPDATE_CHECK: "1",
    FAKE_SHOT: "1",
    // The fake ACP agent offers its models in `session/new`, as an ACP agent does: the picker lists them once asked.
    FAKE_ACP_MODELS: "1",
    // One line per agent session the app started, with its argv (`--model`, `--resume`): which model a turn ran on.
    FAKE_SPAWN_LOG: path.join(evidence, "spawns.jsonl"),
    COMPUTERNAME: DEVICE_NAME,
  };
  if (WIN) Object.assign(env, { SystemRoot: process.env.SystemRoot ?? "C:\\Windows", APPDATA: path.join(home, "AppData", "Roaming"), LOCALAPPDATA: path.join(home, "AppData", "Local") });
  else Object.assign(env, { LANG: process.env.LANG ?? "en_US.UTF-8", USER: "verify", LOGNAME: "verify" });
  // The fakes answer as an agent with FAKE_SHOT once tests/fixtures/fake-bins/fake_shot.py is in this checkout; until
  // then (or with --reply) a fixed answer stands in for the echo. --echo keeps the raw echo for a check that reads it.
  if (o.reply) env.FAKE_REPLY_FILE = path.resolve(o.reply);
  else if (!o.echo && !exists(path.join(FAKES, "fake_shot.py"))) {
    fs.writeFileSync(path.join(world, "reply.txt"), NEUTRAL_REPLY);
    env.FAKE_REPLY_FILE = path.join(world, "reply.txt");
  }
  for (const kv of o.env) {
    const i = kv.indexOf("=");
    if (i < 1) die(`--env wants K=V, got ${kv}`, 2);
    env[kv.slice(0, i)] = kv.slice(i + 1);
  }
  return env;
}

async function launch(script, o) {
  if (!script || !exists(script)) die(`launch needs a script file (got ${script})`, 2);
  if (!exists(APP)) die(`no app at ${APP}: run \`build\` first`);
  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
  const name = o.run || `run-${stamp}-${process.pid}`;
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(name)) die(`run names are letters, digits, . _ -: ${name}`, 2);
  const d = dirs(name);
  if (exists(d.base)) die(`run ${name} already exists under ${ROOT}: pick another --run, or clean it up`, 2);
  fs.mkdirSync(d.evidence, { recursive: true });
  const run = { run: name, ...d, exe: APP, commit: head(), script: path.resolve(script), started: new Date().toISOString() };
  const env = makeWorld(run, o, script);
  run.env = env;
  const log = fs.openSync(path.join(d.evidence, "app.log"), "a");
  // --startup-report prints the first frame's line: the ready signal. The script's steps log one line each to stderr.
  const child = spawn(APP, ["--startup-report"], { cwd: d.world, env, detached: true, windowsHide: true, stdio: ["ignore", log, log] });
  run.pid = child.pid;
  child.unref();
  writeRun(run);
  say(`launched ${name}: pid ${run.pid}, world ${d.world}`);
  const until = Date.now() + 1000 * Number(o.readyTimeout ?? 180);
  while (Date.now() < until) {
    if (READY.test(logOf(run))) { say(`ready: first frame drawn (${logOf(run).match(/first_frame_ms_since_process_start=([\d.]+)/)[1]} ms)`); return { run, ok: true }; }
    if (!alive(run.pid)) { say(tail(logOf(run))); say(`the app exited before its first frame: see ${path.join(d.evidence, "app.log")}`); return { run, ok: false }; }
    await sleep(500);
  }
  say(`no first frame in ${o.readyTimeout ?? 180} s: see ${path.join(d.evidence, "app.log")}`);
  return { run, ok: false };
}

// ---------------------------------------------------------------- doctor

function doctor(name) {
  const rows = [];
  const check = (ok, what, detail = "") => { rows.push(`${ok ? "ok  " : "FAIL"} ${what}${detail ? `: ${detail}` : ""}`); return ok; };
  const commit = head();
  check(!!commit, "checkout", commit);
  const built = exists(APP);
  check(built, "app binary", built ? APP : `missing; run build`);
  if (built) {
    const v = sh(APP, ["--version"]).stdout.trim();
    const at = (v.match(/\(([0-9a-f]{7,40})\)/) ?? [])[1];
    // A commit after the build that touches none of the app's sources (a doc, this skill) still drives the same app.
    const since = at ? sh("git", ["-C", REPO, "diff", "--name-only", at, "HEAD", "--", "native", "crates", "tests/fixtures", "Cargo.toml", "Cargo.lock"]) : null;
    const changed = since?.stdout.trim().split(/\r?\n/).filter(Boolean) ?? [];
    check(!!at && since.status === 0 && changed.length === 0, "app built from HEAD's sources", at ? `${v}${changed.length ? `; changed since: ${changed.slice(0, 5).join(", ")}` : ""}` : v || "no --version output");
    const bin = fs.readFileSync(APP);
    check(!bin.includes("scene rendering needs: cargo build --features shot"), "app has the shot feature (the step driver)");
    const mt = fs.statSync(APP).mtimeMs;
    const dirty = sh("git", ["-C", REPO, "status", "--porcelain", "--", "native", "crates", "Cargo.lock"]).stdout.split("\n").filter(Boolean)
      .map((l) => l.slice(3).trim()).filter((f) => { try { return fs.statSync(path.join(REPO, f)).mtimeMs > mt; } catch { return false; } });
    check(dirty.length === 0, "no source edited after the build", dirty.slice(0, 5).join(", "));
  }
  check(exists(SEQD), "seqd beside the app (Pilots' tools need it)", exists(SEQD) ? "" : "run build");
  check(!!python(), "python for the fake CLIs", python() ?? "missing");
  check(CLIS.every((c) => exists(path.join(FAKES, `fake-${c}`))), "fake CLIs", FAKES);
  if (name) {
    const run = readRun(name);
    const log = logOf(run);
    const alive = ours(run);
    check(alive, `run ${name} is alive and is this build`, alive ? `pid ${run.pid}` : `pid ${run.pid} is gone or another program`);
    check(READY.test(log), "first frame drawn");
    check(!/^script \d+: .* failed: /m.test(log), "no script step failed", (log.match(/^script \d+: .* failed: .*$/m) ?? [""])[0]);
    check(!/Refusing to start|needs a build with --features shot/.test(log), "the app took the script and the throwaway profile");
    const inside = (p) => !!p && path.resolve(p).toLowerCase().startsWith(path.resolve(run.world).toLowerCase());
    check(["SEQUENCE_DEBUG_PROFILE", "SEQUENCE_DATA", "HOME", "USERPROFILE"].every((k) => inside(run.env[k])), "profile, data and home are the run's own", run.world);
    check(run.env.PATH.split(path.delimiter)[0] === path.join(run.world, "bin"), "the fake CLIs come first on PATH");
    const device = run.device ?? DEVICE_NAME;
    check(run.env.COMPUTERNAME === device, `the app names this computer ${device}`, run.env.COMPUTERNAME ?? "unset");
    if (alive) rows.push(`info listening ports owned by the app: ${listening(run.pid) || "none"}`);
    const n = (log.match(/^script \d+: /gm) ?? []).length;
    rows.push(`info script steps run so far: ${n}`);
    fs.writeFileSync(path.join(run.evidence, `doctor-${Date.now()}.txt`), rows.join("\n") + "\n");
  }
  say(rows.join("\n"));
  return rows.every((r) => !r.startsWith("FAIL"));
}

// ---------------------------------------------------------------- evidence

/** This computer's real names, from the system and the caller's environment: what no evidence may show. A name of
 *  fewer than 4 characters, and `localhost`, would match ordinary words and addresses, so they are not checked. */
export function realNames() {
  const given = [os.hostname(), process.env.COMPUTERNAME, process.env.HOSTNAME];
  if (process.platform === "darwin") for (const k of ["ComputerName", "LocalHostName"]) given.push(sh("/usr/sbin/scutil", ["--get", k]).stdout ?? "");
  const out = [];
  for (const n of given.flatMap((n) => (n ? [n.trim(), n.trim().split(".")[0]] : []))) {
    const low = n.toLowerCase();
    if (n.length >= 4 && low !== "localhost" && n !== DEVICE_NAME && !out.some((o) => o.toLowerCase() === low)) out.push(n);
  }
  return out;
}

/** The files under `dir`, shots aside, whose text names this computer (any case), by their path from `dir`. */
export function leaks(dir, names = realNames()) {
  const low = names.map((n) => n.toLowerCase());
  const found = [];
  const walk = (d, rel) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const r = rel ? `${rel}/${e.name}` : e.name;
      if (e.isDirectory()) walk(path.join(d, e.name), r);
      else if (!/\.png$/i.test(e.name) && low.some((n) => fs.readFileSync(path.join(d, e.name), "utf8").toLowerCase().includes(n))) found.push(r);
    }
  };
  walk(dir, "");
  return found;
}

/** The peer store's rows about links (`<data>/peers/peers.db`): the linked computers, which came by account, and each
 *  chat's role. JSON text, or null without a store. */
export function peerRows(db) {
  const py = python();
  if (!py || !exists(db)) return null;
  const code = "import json,sqlite3,sys\nc=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True)\nkv={k:json.loads(v) for k,v in c.execute(\"select key,value from kv where key in ('devices','device_accounts','device_name')\")}\nkv['chats']=[list(r) for r in c.execute('select chat_id,role from chats order by chat_id')]\nprint(json.dumps(kv,indent=1,ensure_ascii=False))";
  const r = sh(py, ["-I", "-c", code, db]);
  return r.status === 0 ? r.stdout : JSON.stringify({ error: r.stderr.trim() }) + "\n";
}

function collect(run) {
  const py = python();
  const db = path.join(run.world, "app", "sequence.db");
  if (py && exists(db)) {
    // Read-only: the store the run wrote, as rows (side effects of what the script did).
    const code = "import json,sqlite3,sys\nc=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True)\nq=lambda s:[list(r) for r in c.execute(s)]\nprint(json.dumps({'threads':q('select id,title,agent,status,parent_id,kind,project,worktree,worktree_repo from threads order by id'),'messages':q('select thread_id,role,kind,substr(body,1,300) from messages order by id'),'settings':q(\"select key,value from app_kv where key like 'settings.%'\")},indent=1,ensure_ascii=False))";
    const r = sh(py, ["-I", "-c", code, db]);
    fs.writeFileSync(path.join(run.evidence, "store.json"), r.status === 0 ? r.stdout : JSON.stringify({ error: r.stderr.trim() }) + "\n");
  }
  const peers = peerRows(path.join(run.world, "data", "peers", "peers.db"));
  if (peers) fs.writeFileSync(path.join(run.evidence, "peers.json"), peers);
  // The person's settings as the run left them (a default model, the theme): the world goes at cleanup.
  const ui = path.join(run.world, "data", "ui-settings.json");
  if (exists(ui)) fs.copyFileSync(ui, path.join(run.evidence, "ui-settings.json"));
  const files = [];
  const walk = (d, rel) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const r = path.join(rel, e.name); if (e.isDirectory()) walk(path.join(d, e.name), r); else files.push(r); } };
  for (const top of ["work", "Studio"]) if (exists(path.join(run.world, top))) walk(path.join(run.world, top), top);
  fs.writeFileSync(path.join(run.evidence, "files.txt"), files.join("\n") + (files.length ? "\n" : ""));
}

async function wait(name, o) {
  const run = readRun(name);
  const secs = Number(o.timeout ?? 300);
  const until = Date.now() + secs * 1000;
  while (alive(run.pid) && Date.now() < until) await sleep(1000);
  const exited = !alive(run.pid);
  collect(run);
  const log = logOf(run);
  const steps = (log.match(/^script \d+: /gm) ?? []).length;
  const failed = log.match(/^script \d+: .* failed: .*$/m);
  // The process ending is not the script finishing: a crash ends it too. `quit` logs no line of its own, so a finished
  // script has logged every step before it, and the log has no panic.
  const planned = fs.readFileSync(path.join(run.evidence, "script.txt"), "utf8").split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
  const expected = planned.at(-1) === "quit" ? planned.length - 1 : planned.length;
  const crash = log.match(/^.*(?:panicked at|has overflowed its stack|STATUS_ACCESS_VIOLATION|fatal runtime error).*$/m);
  const finished = exited && !crash && steps === expected && planned.at(-1) === "quit";
  const shots = fs.readdirSync(path.join(run.evidence, "shots")).filter((f) => f.endsWith(".png"));
  run.waited = { exited, finished, steps, expected, failed: failed?.[0] ?? null, crash: crash?.[0] ?? null, shots, at: new Date().toISOString() };
  // Read after run.json is written, so its own text is checked too.
  writeRun(run);
  const named = leaks(run.evidence);
  run.waited.named = named;
  writeRun(run);
  const state = finished ? "the script ran to its quit" : !exited ? `still running after ${secs} s` : crash ? "the app crashed" : "the app ended before the script's quit";
  say(`${name}: ${state}; ${steps} of ${expected} steps logged; ${shots.length} shots`);
  for (const s of shots) say(`  ${path.join(run.evidence, "shots", s)}`);
  if (failed) say(failed[0]);
  if (crash) say(crash[0]);
  if (named.length) say(`the evidence names this computer (shots go to a public branch): ${named.join(", ")}`);
  if (!finished || failed) { say(tail(log)); return false; }
  return named.length === 0;
}

function cleanup(name) {
  const run = readRun(name);
  const killed = [];
  if (ours(run) && killTree(run.pid)) killed.push(run.pid);
  // Anything the app started that outlived it (a CLI's wrapper, seqd) names the run's world on its command line.
  for (const p of startedUnder(run.world)) if (killTree(p.pid)) killed.push(p.pid);
  for (let i = 0; i < 5 && exists(run.world); i++) {
    try { fs.rmSync(run.world, { recursive: true, force: true, maxRetries: 3 }); } catch { /* a handle closing late: once more */ }
    if (exists(run.world)) spawnSync(process.execPath, ["-e", "setTimeout(()=>{},1000)"]);
  }
  run.cleaned = { at: new Date().toISOString(), killed, worldRemoved: !exists(run.world) };
  writeRun(run);
  const kept = fs.readdirSync(run.evidence);
  const ok = !exists(run.world) && ["run.json", "app.log", "script.txt"].every((f) => kept.includes(f));
  say(`${name}: stopped ${killed.length ? killed.join(", ") : "nothing (already quit)"}; world ${exists(run.world) ? "NOT removed" : "removed"}`);
  say(`evidence kept in ${run.evidence}: ${kept.join(", ")}`);
  return ok;
}

// ---------------------------------------------------------------- build

function build() {
  const lock = process.env.NOVA_BUILD_LOCK;
  if (lock) {
    try { fs.mkdirSync(lock); } catch { die(`build lock ${lock} is held: nothing built`, 9); }
  }
  try {
    const env = { ...process.env };
    const steps = [
      ["cargo", ["build", "--locked", "-p", "sequence-daemon"]],
      ["cargo", ["build", "--locked", "-p", "seq-peer", "--features", "iroh", "--example", "local_relay"]],
      // local-relay-ca: a debug build may trust a paired run's own relay root (never a release one).
      ["cargo", ["build", "--locked", "--manifest-path", "native/Cargo.toml", "-p", "sequence", "--features", "shot,local-relay-ca"]],
    ];
    for (const [cmd, args] of steps) {
      say(`> ${cmd} ${args.join(" ")}`);
      const r = spawnSync(cmd, args, { cwd: REPO, env, stdio: "inherit", windowsHide: true });
      if (r.status !== 0) die(`${cmd} ${args.join(" ")}: exit ${r.status}`);
    }
    fs.copyFileSync(path.join(REPO, "target", "debug", `seqd${EXE}`), SEQD);
    say(`built ${APP} and ${SEQD} at ${head()}`);
  } finally {
    if (lock) fs.rmdirSync(lock);
  }
}

// ---------------------------------------------------------------- pair

/** Whether a host, or host:port as lsof and a proxy print it, is this machine (a listening `*` is not a host). */
export function loopback(addr) {
  const host = (/^\[([^\]]+)\](?::\d+)?$/.exec(addr) ?? /^([^:]+)(?::\d+)?$/.exec(addr) ?? [, addr])[1];
  return host === "::1" || host === "localhost" || /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host);
}

/** The far ends of the connected sockets `pids` hold now, as lsof prints them (`1.2.3.4:443`). */
export function remotes(pids) {
  if (pids.length === 0) return [];
  if (WIN) {
    const r = sh("powershell", ["-NoProfile", "-Command", `Get-NetTCPConnection -OwningProcess ${pids.join(",")} -ErrorAction SilentlyContinue | Where-Object { $_.State -ne 'Listen' -and $_.State -ne 'Bound' } | ForEach-Object { if ($_.RemoteAddress -match ':') { "[$($_.RemoteAddress)]:$($_.RemotePort)" } else { "$($_.RemoteAddress):$($_.RemotePort)" } }`]);
    return r.stdout.split(/\r?\n/).filter(Boolean);
  }
  const r = sh("lsof", ["-nP", "-a", "-p", pids.join(","), "-i"]);
  return r.stdout.split("\n").flatMap((l) => { const m = /\s\S+->(\S+)/.exec(l); return m ? [m[1]] : []; });
}

/** A helper process that prints `listening <url>` once it is up (within `ms`, else it is stopped): it and that url. */
export async function helper(cmd, args, log, input, ms = 30000) {
  const out = fs.openSync(log, "a");
  const child = spawn(cmd, args, { detached: !WIN, windowsHide: true, stdio: [input ? "pipe" : "ignore", "pipe", out] });
  let timer;
  const url = await new Promise((ok, no) => {
    let got = "";
    child.stdout.on("data", (d) => { got += d; const m = /listening (\S+)/.exec(got); if (m) ok(m[1]); });
    child.once("exit", (c) => no(new Error(`${path.basename(cmd)} exited ${c} before it listened: see ${log}`)));
    timer = setTimeout(() => { killTree(child.pid); no(new Error(`${path.basename(cmd)} did not listen in ${ms / 1000} s: see ${log}`)); }, ms);
  }).finally(() => clearTimeout(timer));
  return { child, url };
}

/** A paired script with the run's relay address for `$RELAY` and, for `$SHARE`, the one folder both computers read
 *  (a code one notes, the other types). */
export const fillPair = (text, relay, share) => text.replaceAll("$RELAY", relay).replaceAll("$SHARE", share);

/** Two computers on one machine, offline: a fake GitHub (also the proxy that catches any request off this machine)
 *  and a relay on loopback with its own root, two throwaway worlds with their own names signed in to one fake
 *  account, each running its script (`$RELAY` in it is the relay's address). Fails on any request for a host that is
 *  not this machine, from either world. Every process it started is stopped in the end. */
async function pair(scripts, o) {
  if (scripts.length !== 2 && scripts.length !== 3) die("pair needs two scripts (the first computer's and the second's) or three", 2);
  for (const s of scripts) settledOrDie(s);
  if (!doctor()) die("doctor failed: fix the build (`build`) before driving it");
  if (!exists(RELAY)) die(`no local relay at ${RELAY}: run \`build\``);
  const stamp = new Date().toISOString().replace(/[-:]/g, "").replace(/\..*/, "").replace("T", "-");
  const name = o.run || `pair-${stamp}-${process.pid}`;
  const ev = dirs(name).evidence;
  if (exists(dirs(name).base)) die(`run ${name} already exists under ${ROOT}`, 2);
  fs.mkdirSync(ev, { recursive: true });
  const calls = path.join(ev, "github-calls.log"), ca = path.join(ev, "relay-ca.der"), seen = new Set();
  const helpers = [], runs = [];
  let ok = false, sampling = true;
  try {
    const gh = await helper(python(), [path.join(FAKES, "fake-github"), "--user", "fake_ana=ana:Ana Ruiz", "--log", calls], path.join(ev, "helpers.log"));
    helpers.push(gh.child);
    const relay = await helper(RELAY, ["--ca-out", ca, "--url-file", path.join(ev, "relay.url")], path.join(ev, "helpers.log"), true);
    helpers.push(relay.child);
    say(`fake GitHub ${gh.url}, relay ${relay.url}`);
    const share = path.join(ev, "share");
    fs.mkdirSync(share);
    const cage = ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"].flatMap((k) => [`${k}=${gh.url}`, `${k.toLowerCase()}=${gh.url}`]);
    for (const [i, device] of [DEVICE_NAME, SECOND_NAME, THIRD_NAME].slice(0, scripts.length).entries()) {
      const script = path.join(ev, `script-${i + 1}.txt`);
      fs.writeFileSync(script, fillPair(fs.readFileSync(scripts[i], "utf8"), relay.url, share));
      // The update check reads its feed from the fake GitHub too, so it stays on this machine.
      // The person's name is the system user's (`Api::user_name`): the owner's two computers are one made-up person,
      // a third is someone else, so no shot shows the real one.
      const env = [...o.env, `COMPUTERNAME=${device}`, `USERNAME=${i < 2 ? "Ana Ruiz" : "Sam Ortiz"}`, `USER=${i < 2 ? "Ana Ruiz" : "Sam Ortiz"}`, `SEQUENCE_GITHUB_API=${gh.url}`, `SEQUENCE_UPDATE_FEED=${gh.url}/repos/example/app/releases`, `SEQUENCE_TEST_RELAY_CA=${ca}`, ...cage, "NO_PROXY=127.0.0.1,localhost,::1", "no_proxy=127.0.0.1,localhost,::1"];
      const { run, ok: up } = await launch(script, { ...o, run: `${name}-${i + 1}`, env });
      run.device = device;
      writeRun(run);
      runs.push(run);
      if (!up || !doctor(run.run)) throw new Error(`${run.run} did not start: see ${run.evidence}`);
    }
    const sample = (async () => {
      while (sampling) {
        for (const r of runs) for (const a of remotes([r.pid, ...startedUnder(r.world).map((p) => p.pid)])) seen.add(`${r.run} ${a}`);
        await sleep(1000);
      }
    })();
    const done = await Promise.all(runs.map((r) => wait(r.run, o)));
    sampling = false;
    await sample;
    fs.writeFileSync(path.join(ev, "sockets.log"), [...seen].sort().join("\n") + "\n");
    const outside = [
      ...(exists(calls) ? fs.readFileSync(calls, "utf8").split("\n").filter((l) => l.startsWith("OUTSIDE")) : []),
      ...[...seen].filter((s) => !loopback(s.split(" ")[1])),
    ];
    for (const l of outside) say(`a request off this machine: ${l}`);
    const named = leaks(ev);
    if (named.length) say(`the pair's evidence names this computer: ${named.join(", ")}`);
    ok = done.every(Boolean) && outside.length === 0 && named.length === 0;
  } catch (e) {
    say(e.message);
  } finally {
    sampling = false;
    for (const r of runs) ok = cleanup(r.run) && ok;
    for (const h of helpers) { h.stdin?.end(); if (h.exitCode === null) killTree(h.pid); }
  }
  say(`${name}: ${ok ? `all ${runs.length} computers ran their scripts, nothing left this machine` : "FAILED"}; evidence in ${ev} and ${runs.map((r) => r.evidence).join(", ")}`);
  return ok;
}

function list() {
  if (!exists(ROOT)) return say(`no runs under ${ROOT}`);
  for (const n of fs.readdirSync(ROOT).sort()) {
    const f = path.join(ROOT, n, "evidence", "run.json");
    if (!exists(f)) continue;
    const r = JSON.parse(fs.readFileSync(f, "utf8"));
    const state = ours(r) ? `running (pid ${r.pid})` : r.cleaned ? "cleaned" : "quit, not cleaned";
    say(`${n}  ${state}  ${r.started}  ${path.basename(r.script)}  ${r.evidence}`);
  }
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, ...rest] = process.argv.slice(2);
  const o = opts(rest);
  if (cmd === "build") build();
  else if (cmd === "doctor") process.exit(doctor(o._[0]) ? 0 : 1);
  else if (cmd === "launch") {
    settledOrDie(o._[0]);
    const { run, ok } = await launch(o._[0], o);
    if (!ok) die(`launch failed: run cleanup ${run.run}`);
  }
  else if (cmd === "wait") process.exit((await wait(o._[0], o)) ? 0 : 1);
  else if (cmd === "cleanup") process.exit(cleanup(o._[0]) ? 0 : 1);
  else if (cmd === "list") list();
  else if (cmd === "pair") process.exit((await pair(o._, o)) ? 0 : 1);
  else if (cmd === "run") {
    settledOrDie(o._[0]);
    // A build doctor rejects (stale, no shot feature) is never driven: its shots would prove another app.
    if (!doctor()) die("doctor failed: fix the build (`build`) before driving it");
    // A `restart` line ends the app there and starts it again on the same world with the rest of the script.
    const parts = segments(fs.readFileSync(o._[0], "utf8"));
    let first = o._[0];
    if (parts.length > 1) {
      first = path.join(os.tmpdir(), `verify-nova-${process.pid}-1.txt`);
      fs.writeFileSync(first, parts[0]);
    }
    const { run, ok: up } = await launch(first, o);
    if (parts.length > 1) {
      fs.copyFileSync(o._[0], path.join(run.evidence, "script-whole.txt"));
      fs.rmSync(first, { force: true });
    }
    let ok = false;
    try {
      if (up) {
        ok = doctor(run.run);
        ok = (await wait(run.run, o)) && ok;
        for (const part of parts.slice(1)) {
          if (!ok) break;
          ok = (await relaunch(run, part, o)) && (await wait(run.run, o));
        }
      }
    } finally {
      ok = cleanup(run.run) && ok;
    }
    process.exit(ok ? 0 : 1);
  } else die("usage: verify-nova.mjs build | doctor [run] | launch <script> [opts] | wait <run> | cleanup <run> | run <script> [opts] | pair <a> <b> [opts] | list", 2);
}
