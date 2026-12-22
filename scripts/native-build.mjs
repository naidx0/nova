#!/usr/bin/env node
// Builds the native window and its engine in release and puts them in one folder that starts with a double click:
//
//   node scripts/native-build.mjs <folder> [<project folder> ...] [--stop]
//
// The folder is a Nova of its own, to try on real work beside an installed one. It uses this computer's agents, signed in
// as they are, and keeps its chats, settings and projects in <folder>/nova-data (app/src/place.rs finds that by its name).
// It never opens the installed app's data.
//
// Each project folder is added to it, and the agents found on this computer are turned on: the window has no button for
// either yet. Run it again with the same folder to build again: nova-data is never replaced or deleted. An engine of that
// folder that still runs is stopped first, unless an agent is at work in it; --stop stops it anyway.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
/** The name app/src/place.rs looks for beside the program. */
export const DATA = "nova-data";
const EXE = process.platform === "win32" ? ".exe" : "";
/** What is built: each a workspace of its own, and the programs taken from it. */
export const BUILDS = [
  { manifest: "Cargo.toml", packages: ["seq-bridge", "sequence-daemon"], programs: ["seq-bridge", "seqd"] },
  { manifest: "app/Cargo.toml", packages: ["nova"], programs: ["nova"] },
];

const usage = "usage: node scripts/native-build.mjs <folder> [<project folder> ...] [--stop]";
const isDir = (p) => fs.statSync(p, { throwIfNoEntry: false })?.isDirectory() ?? false;

/** { folder, projects, stop }, every path absolute. Throws what is wrong in words. */
export function options(argv, cwd = process.cwd()) {
  const wrong = argv.find((a) => a.startsWith("-") && a !== "--stop");
  const [folder, ...projects] = argv.filter((a) => !a.startsWith("-")).map((p) => path.resolve(cwd, p));
  if (wrong || !folder) throw new Error(wrong ? `unknown option ${wrong}\n${usage}` : usage);
  const missing = projects.find((p) => !isDir(p));
  if (missing) throw new Error(`${missing} is not a folder`);
  return { folder, projects, stop: argv.includes("--stop") };
}

/** Refuses a folder that holds something else than an earlier build: nothing of the person's may be written over. */
export function checkFolder(folder) {
  const held = fs.existsSync(folder) ? fs.readdirSync(folder) : [];
  if (held.length && !held.includes(DATA)) throw new Error(`${folder} already holds other files; name a new or empty folder`);
}

/** Puts `programs` (paths) into `folder`. A program is whole or not there: it is copied beside its place and renamed. */
export function place(folder, programs) {
  fs.mkdirSync(path.join(folder, DATA), { recursive: true });
  for (const from of programs) {
    const to = path.join(folder, path.basename(from));
    fs.copyFileSync(from, `${to}.new`);
    fs.renameSync(`${to}.new`, to);
  }
}

/** The sessions of the engine's `home` answer in which an agent works or waits for the person. */
export function busy(home) {
  return (home.workbench?.threads ?? []).filter((t) => /^(Working|Waiting|NeedsYou)$/.test(t.status)).map((t) => t.title);
}

/** Builds everything and returns the programs' paths. Cargo runs in each workspace's folder, where its toolchain is named. */
function build() {
  return BUILDS.flatMap(({ manifest, packages, programs }) => {
    const cwd = path.dirname(path.join(ROOT, manifest));
    const args = ["build", "--release", "--locked", ...packages.flatMap((p) => ["-p", p])];
    console.log(`cargo ${args.join(" ")} (${manifest})`);
    const built = spawnSync("cargo", args, { cwd, stdio: "inherit", windowsHide: true });
    if (built.status !== 0) throw new Error(`the build of ${manifest} failed`);
    const meta = spawnSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
    if (meta.status !== 0) throw new Error(meta.stderr);
    return programs.map((p) => path.join(JSON.parse(meta.stdout).target_directory, "release", p + EXE));
  });
}

/** One authenticated connection to the engine that owns `data`, or null when none runs. */
export async function connect(data) {
  let host;
  try { host = JSON.parse(fs.readFileSync(path.join(data, "host.json"), "utf8")); } catch { return null; }
  const channel = process.platform === "win32" ? `\\\\.\\pipe\\nova-${host.host_generation}` : path.join(data, "host.sock");
  const owner = await new Promise((ok) => {
    const socket = net.connect(channel).once("error", () => ok(null));
    createInterface({ input: socket }).once("line", (line) => { ok(JSON.parse(line)); socket.destroy(); }).on("error", () => ok(null));
  });
  if (!owner) return null;
  const ws = new WebSocket(`ws://127.0.0.1:${owner.port}/`, { headers: { Authorization: `Bearer ${owner.credential}` } });
  if (!(await new Promise((ok) => { ws.onopen = () => ok(true); ws.onerror = () => ok(false); }))) return null;
  const waiting = new Map();
  let last = 0;
  ws.onmessage = ({ data: text }) => {
    const reply = JSON.parse(text), take = waiting.get(reply.id);
    waiting.delete(reply.id);
    if (reply.error) take?.no(new Error(reply.error.message)); else take?.ok(reply.result);
  };
  ws.onclose = () => { for (const { no } of waiting.values()) no(new Error("the engine closed the connection")); };
  return {
    pid: host.pid,
    call: (method, params = {}) => new Promise((ok, no) => {
      waiting.set(++last, { ok, no });
      ws.send(JSON.stringify({ jsonrpc: "2.0", id: last, method, params }));
    }),
    close: () => ws.close(),
  };
}

const alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } };

/** Ends an engine and waits until it is gone, so its files can be replaced. */
async function end(engine) {
  await engine.call("host.stop");
  for (let i = 0; i < 150 && alive(engine.pid); i++) await sleep(100);
  if (alive(engine.pid)) throw new Error(`the engine (process ${engine.pid}) did not stop`);
}

/** Starts the folder's own engine, adds the projects, turns on the agents this computer has, and ends it. */
export async function setUp(folder, projects) {
  const profile = path.join(folder, DATA), data = path.join(profile, "data");
  fs.mkdirSync(data, { recursive: true });
  const child = spawn(path.join(folder, `seq-bridge${EXE}`), ["--persist"], {
    env: { ...process.env, SEQUENCE_DEBUG_PROFILE: profile, SEQUENCE_DATA: data }, stdio: "ignore", windowsHide: true,
  });
  let engine = null;
  for (let i = 0; i < 300 && !engine; i++) {
    if (child.exitCode !== null) throw new Error(`the engine stopped while it was starting (exit ${child.exitCode})`);
    await sleep(100);
    engine = await connect(data);
  }
  if (!engine) { child.kill(); throw new Error("the engine did not answer"); }
  try {
    for (const p of projects) await engine.call("project", { path: p, name: path.basename(p) || p });
    // The same check as Add provider: is it installed, is it signed in, which models it offers.
    const agents = [];
    for (const { id, name } of (await engine.call("models")).providers) {
      const { installed, status, message } = await engine.call("provider_status_check_one", { kind: id });
      if (installed) agents.push({ id, says: status === "ready" ? name : `${name} (${message ?? "not ready"})` });
    }
    const { added = [], hidden = [] } = await engine.call("settings");
    // An agent the person turned off here stays off.
    const on = agents.map((a) => a.id).filter((id) => !hidden.includes(`removed:${id}`));
    await engine.call("settings.save", { patch: { added: [...new Set([...added, ...on])] } });
    return { agents: agents.map((a) => a.says), projects: (await engine.call("home")).projects.map((p) => p.path) };
  } finally {
    await end(engine);
  }
}

async function main(argv) {
  const { folder, projects, stop } = options(argv);
  checkFolder(folder);
  const programs = build();
  const running = await connect(path.join(folder, DATA, "data"));
  if (running) {
    const at = busy(await running.call("home"));
    if (at.length && !stop) throw new Error(`an agent is at work in ${folder} (${at.join(", ")}); let it finish, or add --stop`);
    await end(running);
  }
  place(folder, programs);
  const { agents, projects: all } = await setUp(folder, projects);
  console.log(`
Built. Double click ${path.join(folder, `nova${EXE}`)}
  data      ${path.join(folder, DATA)} (chats, settings and projects; the installed Nova's data is not touched)
  agents    ${agents.join(", ") || "none found on this computer"}
  projects  ${all.join(", ") || "none; run this again with a project's folder to add it"}
The engine goes on when the window closes. Run this again to replace it, or delete the folder once it is stopped.`);
}

if (process.argv[1] && fs.existsSync(process.argv[1]) && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((why) => { console.error(`native-build: ${why.message}`); process.exit(1); });
}
