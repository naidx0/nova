// Run: node --test scripts/verify-nova.test.mjs
// .claude/skills/verify-nova/verify-nova.mjs: a run never shows this computer's real name. The app is given a neutral
// one, and a run whose evidence names this machine is caught. Shots go to a public branch.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import * as vn from "../.claude/skills/verify-nova/verify-nova.mjs";

// The repository, from this file's own path: `URL.pathname` keeps a drive's leading slash and a space's %20.
const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const NEUTRAL = { win32: "Desk PC", darwin: "Studio Mac" }[process.platform] ?? "Build Box";
const tmp = (tag) => fs.mkdtempSync(path.join(os.tmpdir(), `vn-${tag}-`));
const host = os.hostname().split(".")[0];

test("only a first-run capture starts without the setup marker", t => {
  for (const firstRun of [true, false]) {
    const base = fs.realpathSync(tmp("setup"));
    t.after(() => fs.rmSync(base, { recursive: true, force: true }));
    const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
    const env = vn.makeWorld(run, { env: [], firstRun }, fileURLToPath(import.meta.url));
    assert.equal(fs.existsSync(path.join(env.SEQUENCE_DATA, "first-run.json")), !firstRun);
  }
});

test("the app is given a neutral computer name, never this one's", () => {
  const base = tmp("world");
  const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
  const script = path.join(base, "script.txt");
  fs.writeFileSync(script, "quit\n");
  const env = vn.makeWorld(run, { env: [] }, script);
  // The app names this computer from COMPUTERNAME first (seq-shell `default_device_name`), then HOSTNAME, then the
  // system's own name, which is the real one.
  assert.equal(env.COMPUTERNAME, NEUTRAL);
  assert.ok(!Object.values(env).some((v) => String(v).toLowerCase().includes(host.toLowerCase())), "no variable carries this computer's name");
  fs.rmSync(base, { recursive: true, force: true });
});

test("the world runs the fake ACP agent as Antigravity, so the picker can hand a thread to it", () => {
  const base = tmp("acp");
  const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
  const script = path.join(base, "script.txt");
  fs.writeFileSync(script, "quit\n");
  const env = vn.makeWorld(run, { env: [] }, script);
  const bin = path.join(run.world, "bin", process.platform === "win32" ? "agy.cmd" : "agy");
  assert.ok(fs.existsSync(bin), "agy is on the world's PATH");
  const target = process.platform === "win32" ? fs.readFileSync(bin, "utf8") : fs.readlinkSync(bin);
  assert.match(target, /fake-acp/, "and it is the fake ACP agent");
  assert.equal(env.FAKE_ACP_MODELS, "1", "it offers its models, as an ACP agent does, so the picker has a row to pick");
  fs.rmSync(base, { recursive: true, force: true });
});

test("a script that names $FIXTURE gets folders, a bare repository with fake gh rows and gh, all in the run's temp", () => {
  const base = tmp("fixture");
  const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
  const script = path.join(base, "script.txt");
  fs.writeFileSync(script, "workbench\npick folder $FIXTURE/notes\ntype $FIXTURE/atlas.git\nquit\n");
  const env = vn.makeWorld(run, { env: [] }, script);
  const f = path.join(run.world, "tmp", "fixture");
  const steps = fs.readFileSync(path.join(run.evidence, "script.txt"), "utf8");
  assert.ok(steps.includes(`pick folder ${f}/notes`) && steps.includes(`type ${f}/atlas.git`), "the driver reads the filled path");
  assert.ok(!steps.includes("$FIXTURE"));
  for (const d of ["notes", "drafts", "code"]) assert.ok(fs.statSync(path.join(f, d)).isDirectory(), d);
  // Cloned the way the app's Clone sheet does: no network, a README and the fake gh's rows for the PRs station.
  const out = path.join(base, "atlas");
  assert.equal(spawnSync("git", ["clone", "-q", path.join(f, "atlas.git"), out], { windowsHide: true }).status, 0);
  assert.ok(fs.existsSync(path.join(out, "README.md")));
  assert.equal(fs.readFileSync(path.join(out, ".fake-gh", "auth"), "utf8").trim(), "ok");
  assert.ok(JSON.parse(fs.readFileSync(path.join(out, ".fake-gh", "pr-list.json"), "utf8")).length > 0);
  if (process.platform !== "win32") assert.match(fs.readlinkSync(path.join(run.world, "bin", "gh")), /fake-gh$/, "gh is the fake, on the world's PATH");
  if (process.platform !== "win32") {
    // The app's git holds a clone long enough for the Clone sheet's Cloning step to be drawn, then clones for real.
    const at = Date.now();
    const held = path.join(base, "held");
    assert.equal(spawnSync("git", ["clone", "-q", path.join(f, "atlas.git"), held], { env: { PATH: env.PATH, FAKE_GIT_CLONE_S: "1", HOME: base }, windowsHide: true }).status, 0);
    assert.ok(Date.now() - at >= 1000, "clone is held");
    assert.ok(fs.existsSync(path.join(held, "README.md")), "and still clones");
  }
  const git = spawnSync("git", ["--version"], { env: { PATH: env.PATH }, windowsHide: true });
  assert.equal(git.status, 0, "git is on the app's PATH, to clone and make worktrees");
  fs.rmSync(base, { recursive: true, force: true });
});

test("control: a script that never names $FIXTURE gets no fixture and no gh", () => {
  const base = tmp("nofixture");
  const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
  const script = path.join(base, "script.txt");
  fs.writeFileSync(script, "quit\n");
  vn.makeWorld(run, { env: [] }, script);
  assert.ok(!fs.existsSync(path.join(run.world, "tmp", "fixture")));
  assert.ok(!fs.existsSync(path.join(run.world, "bin", process.platform === "win32" ? "gh.cmd" : "gh")));
  fs.rmSync(base, { recursive: true, force: true });
});

test("evidence that names this computer is caught, in any case and any text file", () => {
  assert.ok(vn.realNames().some((n) => n.toLowerCase() === host.toLowerCase()), "this computer's host name is one of its real names");
  const dir = tmp("evidence");
  fs.mkdirSync(path.join(dir, "shots"));
  fs.writeFileSync(path.join(dir, "app.log"), `first frame drawn\nthis computer is ${NEUTRAL}\n`);
  fs.writeFileSync(path.join(dir, "shots", "frame.png"), Buffer.from([0x89, 0x50, 0x4e, 0x47]));
  assert.deepEqual(vn.leaks(dir), [], "control: clean evidence passes");
  fs.writeFileSync(path.join(dir, "store.json"), JSON.stringify({ messages: [[`ran on ${host.toLowerCase()}`]] }));
  assert.deepEqual(vn.leaks(dir), ["store.json"], "the planted name is found");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("a script's restart lines cut it into launches of the same world, each ending in quit", () => {
  assert.deepEqual(vn.segments("pilot Ada\nshot a\nquit\n"), ["pilot Ada\nshot a\nquit\n"], "control: no restart, one launch");
  assert.deepEqual(vn.segments("# head\npilot Ada\nrestart\nshot b\n  restart  \nwait 10\nquit\n"), [
    "# head\npilot Ada\nquit\n",
    "shot b\nquit\n",
    "wait 10\nquit\n",
  ]);
});

test("a restart's launch reads the log from its own byte on, whatever came before", () => {
  const d = tmp("logfrom");
  const f = path.join(d, "app.log");
  fs.writeFileSync(f, "first launch: café ✓\n");
  const from = fs.statSync(f).size;
  fs.appendFileSync(f, "script 1: Theme(true)\n");
  assert.equal(vn.logSince(f, from), "script 1: Theme(true)\n", "the second launch's lines only, none cut");
  assert.equal(vn.logSince(f, 0), "first launch: café ✓\nscript 1: Theme(true)\n", "control: from the start, all of it");
  assert.equal(vn.logSince(path.join(d, "none.log"), 0), "", "no log yet is empty");
});

test("a shot within 500 ms of a change is refused: a quiet window is drawn only by a step, so it would be the motion's first frame", () => {
  const bad = vn.unsettledShots("connect claude\npilot Ada\nclick menu\nshot 01-menu\nquit\n", "menu.txt");
  assert.deepEqual(bad.map((b) => b.line), [4], "no wait between the click and the shot");
  assert.equal(bad[0].why, 'menu.txt line 4: add "wait 500" before "shot 01-menu", which comes 0 ms after "click menu".');
  assert.deepEqual(vn.unsettledShots("click menu\nwait 300\nshot a\n").map((b) => b.line), [3], "300 ms is shorter than the longest motion");
  assert.deepEqual(vn.unsettledShots("click menu\nwait menu-list\nshot a\n").map((b) => b.line), [3], "drawn once, but no time for its motion");
  assert.deepEqual(vn.unsettledShots("theme dark\nwait 200\nshot a\n").map((b) => b.line), [3], "a theme flip cross-fades too");
  assert.deepEqual(vn.unsettledShots("clock 0\nclick x\nwait 500\nclock off\nshot a\n").map((b) => b.line), [5], "a wait under a pinned clock moves no motion, and letting it go is a change");
  assert.deepEqual(vn.unsettledShots("send\nwait 500\nwait question-dock\nshot a\n").map((b) => b.line), [4], "the awaited element appearing starts its own motion");
  assert.deepEqual(vn.unsettledShots("click x\nwait 500 extra\nshot a\n").map((b) => b.line), [3], "the driver reads `500 extra` as a selector");
});

test("control: a shot 500 ms or more after the last change passes, and a pinned clock picks its frame", () => {
  assert.deepEqual(vn.unsettledShots("click menu\nwait menu-list\nwait 500\nshot a\nshot a2\n"), []);
  assert.deepEqual(vn.unsettledShots("send\nwait 300\nwait 200\nshot b\n"), [], "the waits since the change add up");
  assert.deepEqual(vn.unsettledShots("# a comment\n\nshot start\nwait 9000\nshot c\nrestart\nshot d\nquit\n"), [], "a launch's first frame is drawn before its first step");
  assert.deepEqual(vn.unsettledShots("clock 0\npress sb-toggle\nclock 48\nshot d\nclock off\nwait 500\nshot e\n"), []);
});

// The driver now shoots generated tab, range and settings names as well as literal scene ids.
function desktopScenes(src, pr = "") {
  const scenes = [...src.matchAll(/await snap\("([\w-]+)"\)/g)].map(m => m[1]);
  const values = (variable) => {
    const list = src.match(new RegExp('for \\(const ' + variable + ' of \\[([^\\]]+)\\]\\)'))[1];
    return [...list.matchAll(/"([^"]+)"/g)].map(m => m[1]);
  };
  assert.match(src, /await snap\(tab\.toLowerCase\(\)\)/);
  assert.match(src, /await snap\("usage-" \+ r\)/);
  assert.equal([...src.matchAll(/await snap\(/g)].length, scenes.length + 2);
  scenes.push(...values("tab").map(t => t.toLowerCase()), ...values("r").map(r => "usage-" + r));
  const themeLoops = source => [...source.matchAll(/^([ ]*)for \(const theme of \["light", "dark"\]\) \{([\s\S]*?)^\1\}/gm)];
  const loops = themeLoops(src);
  // PR #617 added a dedicated light/dark loop for the workspace switcher (both chromes) and profile icon picker.
  assert.equal(loops.length, 8, "snap, file card menu, toast, search, profile, update, workspace/profile icons and settings each shoot both themes");
  assert.match(loops[0][2], /name \+ "-" \+ theme \+ "\.png"/);
  assert.match(loops[1][2], /scene \+ "-" \+ theme \+ "\.png"/);
  const menus = [...src.matchAll(/await shootMenu\(.*?, "([\w-]+)"\);/g)].map(m => m[1]);
  assert.equal(menus.length, [...src.matchAll(/await shootMenu\(/g)].length);
  scenes.push(...menus);
  for (const [, , body] of loops.slice(1)) {
    scenes.push(...[...body.matchAll(/"(\w[\w-]*)-" \+ theme \+ "\.png"/g)].map(m => m[1]));
    scenes.push(...[...body.matchAll(/`(\w[\w-]*)-\$\{theme\}\.png`/g)].map(m => m[1]));
  }
  assert.match(src, /`workspaces-\$\{chrome\}-\$\{theme\}\.png`/);
  scenes.push(...values("chrome").map(c => "workspaces-" + c));
  assert.match(loops.at(-2)[2], /name\.split\(" "\)\[0\]\.toLowerCase\(\) \+ "-settings-" \+ theme \+ "\.png"/);
  assert.match(loops.at(-1)[2], /`workspaces-\$\{chrome\}-\$\{theme\}\.png`/);
  scenes.push(...values("name").map(n => n.split(" ")[0].toLowerCase() + "-settings"));
  const panel = themeLoops(pr).flatMap(([, , body]) =>
    [...body.matchAll(/await shot\(`([\w-]+)-\$\{theme\}`\)/g)].map(m => m[1]));
  assert.equal(panel.length, [...pr.matchAll(/await shot\(/g)].length, "every PR shot must cover both themes");
  scenes.push(...panel);
  assert.equal(new Set(scenes).size, scenes.length, "duplicate scene id");
  return scenes.sort();
}

test("the desktop driver captures the complete scene set in both themes and unknown legacy steps fail", () => {
  const src = fs.readFileSync(path.join(REPO, "desktop", "test", "capture.mjs"), "utf8");
  assert.deepEqual(desktopScenes(src), [
    // Both states must show the adjacent launcher when the first document opens in chat.
    // chat-narrow checks the scrollbar at an actual 940px window, below both responsive breakpoints.
    // chat-file-link: a reply's link to a project file opens it in the Files pane.
    "activity", "approvals", "artifact-chips", "artifact-chips-expanded", "artifacts", "artifacts-menu", "browser", "channel", "chat-file-link", "chat-narrow", "chip-menu", "coding", "commands", "computers-other", "computers-settings",
    // The inline-files scene covers the transcript separately from the Files pane.
    "connectors", "continuity", "control", "files", "footer-usage", "general-settings", "grain", "images", "import-projects", "import-thread", "inline-files", "keybinds-settings", "limit",
    "limit-paused", "live-work", "machines", "memory", "mentions", "missing-file-menu",
    "models", "new", "open-with-menu", "overview", "overview-drawer", "permissions", "picker", "picker-speed", "picture", "pilots", "pilots-settings",
    "plugins", "profile", "profile-art", "profile-icons", "profile-photo", "providers-grid", "providers-settings", "prs", "question", "quota-tooltip", "review", "review-failed", "review-file", "review-fixing", "review-idle",
    "review-long-text", "review-nothing-left", "review-offline", "review-running", "routines", "search", "settings", "skills",
    "terminal-find-pty", "toast", "traces", "transcript-menu", "update", "usage", "usage-30d", "usage-90d", "worked-for",
    "worked-for-previews", "worked-for-previews-open", "workspaces-macos", "workspaces-windows",
  ]);
  assert.throws(() => desktopScenes(src.replace('["light", "dark"]', '["light"]')), /both themes/);
  assert.throws(() => desktopScenes(src.replace('"chip-menu"', '"transcript-menu"')), /duplicate scene/);
  assert.throws(() => desktopScenes(src.replace('snap("files")', 'snap("browser")')), /duplicate scene/);
  assert.throws(() => vn.unsettledShots("teleport home\nwait 500\nshot a\n"), /teleport is not a step the driver knows/, "an unclassed step fails the check");
});

test("the desktop scene count includes both the file menus and the PR panel in both themes", () => {
  const src = fs.readFileSync(path.join(REPO, "desktop", "test", "capture.mjs"), "utf8");
  const pr = fs.readFileSync(path.join(REPO, "desktop", "test", "pr_capture.mjs"), "utf8");
  assert.deepEqual(desktopScenes(src, pr), [
    ...desktopScenes(src),
    // The engine holds each merge: confirming, merging, queued and refused are drawn from it.
    "blocked", "confirming", "confirming-policy", "conflicts", "details-error", "failing", "fork", "long-checks", "long-reviews-bottom",
    "merged", "merging", "methods", "none", "queued", "ready", "refused", "unconfirmed", "unreachable", "waiting", "watching",
  ].sort());
  assert.throws(() => desktopScenes(src, pr.replace('["light", "dark"]', '["light"]')), /both themes/);
  assert.throws(() => desktopScenes(src, pr.replace("ready-", "none-")), /duplicate scene/);
});

test("every script beside the skill waits before each shot", () => {
  const root = REPO;
  const files = [path.join(".claude", "skills", "verify-nova", "scripts")]
    .flatMap((d) => fs.readdirSync(path.join(root, d)).filter((f) => f.endsWith(".txt")).map((f) => path.join(d, f)));
  assert.ok(files.length > 20, `the scripts are found (${files.length})`);
  const bad = files.flatMap((f) => vn.unsettledShots(fs.readFileSync(path.join(root, f), "utf8"), f).map((b) => b.why));
  assert.deepEqual(bad, []);
});

test("a paired run's second computer has its own made-up name", () => {
  assert.notEqual(vn.SECOND_NAME, vn.DEVICE_NAME);
  assert.ok(!vn.realNames().includes(vn.SECOND_NAME));
});

test("a trio's third computer has a made-up name of its own", () => {
  assert.equal(new Set([vn.DEVICE_NAME, vn.SECOND_NAME, vn.THIRD_NAME]).size, 3);
  assert.ok(!vn.realNames().includes(vn.THIRD_NAME));
});

test("a paired run counts only loopback as this machine", () => {
  for (const here of ["127.0.0.1:443", "127.8.9.10", "[::1]:52011", "::1", "localhost:80"]) assert.ok(vn.loopback(here), here);
  for (const far of ["10.0.0.5:443", "192.168.1.20:53", "[2001:db8::1]:443", "relay.example.com:443", "127.0.0.1.example.com:443", "*:7842"]) {
    assert.ok(!vn.loopback(far), far);
  }
});

test("a paired run's helper that listened keeps running past its start timeout", async (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vn-helper-"));
  // Model a slow process launch independently of the parent timer that should be disarmed.
  const up = "setTimeout(() => console.log('listening http://127.0.0.1:9'), 250); setInterval(() => {}, 1000)";
  // Advance the deadline only once the child has listened. A real watchdog bounds a broken launch.
  const stop = clearTimeout;
  const watchdog = setTimeout(() => t.mock.timers.tick(200), 30000);
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let child;
  try {
    const ready = await vn.helper(process.execPath, ["-e", up], path.join(dir, "h.log"), false, 200);
    child = ready.child;
    assert.equal(ready.url, "http://127.0.0.1:9");
    t.mock.timers.tick(600);
    t.mock.timers.reset();
    stop(watchdog);
    await new Promise((r) => setTimeout(r, 600));
    assert.equal(child.exitCode, null, "the fake GitHub and the relay must outlive their start timeout");
    assert.equal(child.signalCode, null, "nothing stopped it");
  } finally {
    stop(watchdog);
    child?.kill();
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("control: a paired run's helper that never listens is stopped at its timeout", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vn-helper-"));
  try {
    await assert.rejects(vn.helper(process.execPath, ["-e", "setInterval(() => {}, 1000)"], path.join(dir, "h.log"), false, 200), /did not listen in 0.2 s/);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a paired run fills each script's $RELAY and $SHARE, one folder both computers read", () => {
  const text = "relays $RELAY\nnote pairing-code $SHARE/code\ntypefile $SHARE/code\n";
  assert.equal(vn.fillPair(text, "https://127.0.0.1:4433", "/private/tmp/p/x/evidence/share"), "relays https://127.0.0.1:4433\nnote pairing-code /private/tmp/p/x/evidence/share/code\ntypefile /private/tmp/p/x/evidence/share/code\n");
});

test("linking by code: the first computer notes its code in the file the second types it from", () => {
  const dir = path.join(REPO, ".claude", "skills", "verify-nova", "scripts");
  const [one, two] = ["pair-code-1.txt", "pair-code-2.txt"].map((f) => fs.readFileSync(path.join(dir, f), "utf8"));
  const noted = one.match(/^note pairing-code (\$SHARE\/\S+)$/m)?.[1];
  assert.ok(noted, "the first computer notes the code its Devices page shows");
  assert.ok(two.split("\n").includes(`typefile ${noted}`), `the second types ${noted}`);
  assert.ok(!/^(github|connect) /m.test(one + two), "no account links them and nothing reaches an outside host");
});

test("a run keeps the peer store's link rows", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "vn-peers-"));
  try {
    const db = path.join(dir, "peers.db");
    assert.equal(vn.peerRows(db), null, "control: no peer store, no rows");
    const make = "import sqlite3,sys\nc=sqlite3.connect(sys.argv[1])\nc.execute('create table kv(key text primary key, value text)')\nc.execute('create table chats(chat_id text primary key, role text, saved text, meta text)')\nc.execute(\"insert into kv values('devices','[{\\\"name\\\":\\\"Desk Mac\\\"}]'),('device_accounts','{}'),('profile','{}')\")\nc.execute(\"insert into chats values('dev-1','host','{}','{}')\")\nc.commit()";
    assert.equal(spawnSync(process.platform === "win32" ? "python" : "python3", ["-I", "-c", make, db], { windowsHide: true }).status, 0);
    const rows = JSON.parse(vn.peerRows(db));
    assert.deepEqual(rows.devices, [{ name: "Desk Mac" }]);
    assert.deepEqual(rows.device_accounts, {});
    assert.deepEqual(rows.chats, [["dev-1", "host"]]);
    assert.ok(!("profile" in rows), "only the rows about links");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("linking by code: the first computer stays up until the second notes it is linked, with no long fixed pause", () => {
  const dir = path.join(REPO, ".claude", "skills", "verify-nova", "scripts");
  const [one, two] = ["pair-code-1.txt", "pair-code-2.txt"].map((f) => fs.readFileSync(path.join(dir, f), "utf8"));
  const done = two.match(/^note device-1-dot (\$SHARE\/\S+)$/m)?.[1];
  assert.ok(done, "the second computer notes its dot once the first is listed");
  const lines = two.split("\n");
  assert.ok(lines.indexOf("wait device-1-dot:green") < lines.indexOf(`note device-1-dot ${done}`), "only after the dot is green");
  const tail = one.trim().split("\n").slice(-2);
  assert.deepEqual(tail, [`waitfile ${done}`, "quit"], "the first quits once the second is done");
  const long = (one + two).split("\n").filter((l) => /^wait \d+$/.test(l) && Number(l.split(" ")[1]) > 5000);
  assert.deepEqual(long, [], "no fixed pause stands in for a handshake");
});

test("profile proof waits for the new art and palette in the rail before shooting", () => {
  const src = fs.readFileSync(path.join(REPO, "desktop/test/capture.mjs"), "utf8");
  const proof = /select\("Ringed"\)[^]*?select\("Amber"\)[^]*?data-art="ringed"\]\[data-portrait="amber"[^]*?profile-art-/;
  assert.match(src, proof);
  assert.doesNotMatch(src.replace('select("Amber")', 'select("Mint")'), proof);
});
