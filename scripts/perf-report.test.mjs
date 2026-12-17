// perf-report (scripts/perf-report.mjs): the statistics and noise flag, the launch-chunk reading of a built dist, the
// line counter, the process-tree sum and the before/after table, each with a planted case it must catch and one it must
// leave alone; then the CLI on the real tree.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { NOISY, areaOf, compare, countLines, demoTimings, distReport, groupOf, launchAssets, noisy, parsePs, renderMarkdown, stage, summarize, treeMemory } from "./perf-report.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const tmp = () => fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "perf-report-test-")));

test("demo timings report only stage durations and require a completed child", () => {
  const steps = [
    { t_ms: 10, from: "lead", msg: { lead: "connected" } },
    { t_ms: 17, from: "harness", msg: { kind: "delegated", prompt: "fixture prompt" } },
    { t_ms: 58, from: "harness", msg: { kind: "task_finished", status: "done" } },
    { t_ms: 62, from: "lead", msg: { lead: "done" } },
  ];
  const transcript = () => steps.map((step) => JSON.stringify(step)).join("\n");
  assert.deepEqual(demoTimings(transcript()), {
    inproc: 62, connect: 10, prepare: 7, child: 41, finish: 4,
  });
  steps[2].msg.status = "failed";
  assert.throws(() => demoTimings(transcript()), { message: "seqd demo delegation did not complete all stages" });
});

test("summarize gives the median, min, max and spread, and a run with no value is not a zero", () => {
  assert.deepEqual(summarize([12, 10, 11]), { median: 11, min: 10, max: 12, spread: 0.182, n: 3 });
  // An even count takes the lower middle, so the median is always a value that was measured.
  assert.equal(summarize([4, 1, 3, 2]).median, 2);
  assert.deepEqual(summarize([7]), { median: 7, min: 7, max: 7, spread: 0, n: 1 });
  assert.deepEqual(summarize([null, NaN, 5]), { median: 5, min: 5, max: 5, spread: 0, n: 1 });
  assert.equal(summarize([]), null);
  assert.equal(summarize([null, undefined]), null);
});

test("the noise flag: a planted wide spread passes NOISY, a tight one does not", () => {
  assert.ok(summarize([100, 210, 120]).spread > NOISY, "one run twice the others is noisy");
  assert.ok(noisy(summarize([100, 210, 120])));
  assert.ok(summarize([100, 104, 98, 101, 103]).spread <= NOISY, "runs within a few percent are not");
  assert.equal(noisy(summarize([100, 104, 98, 101, 103])), false);
  assert.equal(noisy(summarize([7])), false, "one run has no spread to judge");
});

test("a median of 0 with runs that differ has no relative spread and is noisy, not steady", () => {
  // A growth metric can sit around 0: -12, 0, 30 MiB is not a 0% spread.
  const s = summarize([-12, 0, 30]);
  assert.equal(s.median, 0);
  assert.equal(s.spread, null);
  assert.equal(noisy(s), true);
  // Negative control: runs that are all 0 are steady.
  assert.deepEqual(summarize([0, 0, 0]), { median: 0, min: 0, max: 0, spread: 0, n: 3 });
  assert.equal(noisy(summarize([0, 0, 0])), false);
});

const VITE_HTML = `<!doctype html><html><head><meta charset="UTF-8"><title>Nova</title>
  <script type="module" crossorigin src="./assets/index-abc.js"></script>
  <link rel="modulepreload" crossorigin href="./assets/vendor-def.js">
  <link rel="stylesheet" crossorigin href="./assets/index-ghi.css">
  <script src="./legacy.js"></script>
  <link rel="icon" href="./icon.png">
</head><body><div id="root"></div></body></html>`;

test("launchAssets reads the module script, its preloads and the stylesheets, and nothing else", () => {
  assert.deepEqual(launchAssets(VITE_HTML), { scripts: ["./assets/index-abc.js"], preloads: ["./assets/vendor-def.js"], styles: ["./assets/index-ghi.css"] });
  // Negative control: a classic script and an icon are not launch JS.
  assert.deepEqual(launchAssets(`<script src="a.js"></script><link rel="icon" href="i.png">`), { scripts: [], preloads: [], styles: [] });
});

test("distReport counts the launch JS (entry and preloads), its gzip and characters, and the lazy chunks", () => {
  const dist = tmp();
  try {
    fs.mkdirSync(path.join(dist, "assets"));
    fs.writeFileSync(path.join(dist, "index.html"), VITE_HTML);
    const entry = "export const title = 'Café';\n".repeat(200); // é is 2 bytes and 1 character
    const vendor = "export const v = 1;\n".repeat(100);
    fs.writeFileSync(path.join(dist, "assets", "index-abc.js"), entry);
    fs.writeFileSync(path.join(dist, "assets", "vendor-def.js"), vendor);
    fs.writeFileSync(path.join(dist, "assets", "lazy-1.js"), "export default 1;\n");
    fs.writeFileSync(path.join(dist, "assets", "lazy-2.js"), "export default 2;\n");
    fs.writeFileSync(path.join(dist, "assets", "index-ghi.css"), "body{margin:0}\n");
    fs.writeFileSync(path.join(dist, "assets", "font.ttf"), Buffer.alloc(1000));
    const r = distReport(dist);
    const bytes = Buffer.byteLength(entry) + Buffer.byteLength(vendor);
    assert.equal(r.launch_js, bytes);
    assert.ok(r.launch_js_gzip > 0 && r.launch_js_gzip < bytes / 5, `repetitive JS compresses: ${r.launch_js_gzip} of ${bytes}`);
    assert.equal(r.launch_js_chars, entry.length, "the budget's unit: the entry chunk's characters");
    assert.ok(r.launch_js_chars < Buffer.byteLength(entry));
    assert.equal(r.launch_css, 15);
    assert.equal(r.js_chunks, 4);
    assert.equal(r.lazy_chunks, 2);
    const html = fs.statSync(path.join(dist, "index.html")).size;
    assert.equal(r.dist_total, html + bytes + 18 + 18 + 15 + 1000);
    // Negative controls: no build, or a page with no entry, is an error (reported as skipped), never 0 bytes.
    fs.writeFileSync(path.join(dist, "index.html"), "<html><body></body></html>");
    assert.throws(() => distReport(dist), /loads no module script/);
    fs.rmSync(path.join(dist, "index.html"));
    assert.throws(() => distReport(dist), /no .*index\.html/);
  } finally {
    fs.rmSync(dist, { recursive: true, force: true });
  }
});

test("countLines counts non-blank code lines per area and leaves docs, data and other trees out", () => {
  const files = {
    "crates/alpha/src/lib.rs": "fn a() {}\n\n  \nfn b() {}\r\nfn c() {}\n",
    "crates/alpha/tests/it.rs": "#[test]\nfn t() {}\n",
    "crates/alpha/data.json": "{}\n",
    "desktop/src/view.tsx": "export {};\n",
    "desktop/main.cjs": "1;\n2;\n",
    "desktop/test/ui.test.tsx": "t;\n",
    "desktop/package.json": "{}\n",
    "scripts/tool.mjs": "x;\n\n",
    "native/src/app.rs": "fn n() {}\n",
    "docs/README.md": "# doc\n",
    "site/app.js": "site;\n",
  };
  const got = countLines(Object.keys(files), (f) => files[f]);
  assert.deepEqual(got, { "crates/alpha": 5, "desktop/host": 2, "desktop/src": 1, "desktop/test": 1, native: 1, scripts: 1, total: 11 });
  assert.equal(Object.keys(got).at(-1), "total");
  for (const f of ["docs/README.md", "site/app.js", "crates/alpha/data.json", "desktop/package.json"]) assert.equal(areaOf(f), null, f);
  assert.equal(areaOf("crates\\alpha\\src\\lib.rs"), "crates/alpha", "a Windows path is the same file");
});

test("countLines on the real tree finds the crates and the desktop app", () => {
  const listed = spawnSync("git", ["ls-files", "-z"], { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20, windowsHide: true }).stdout.split("\0").filter(Boolean);
  const got = countLines(listed, (f) => {
    try {
      return fs.readFileSync(path.join(ROOT, f), "utf8");
    } catch {
      return "";
    }
  });
  assert.ok(got["crates/core"] > 1000 && got["desktop/src"] > 1000, JSON.stringify(got));
  assert.equal(got.total, Object.entries(got).filter(([k]) => k !== "total").reduce((n, [, v]) => n + v, 0));
});

const row = (ProcessId, ParentProcessId, Name, CommandLine, mib) => ({ ProcessId, ParentProcessId, Name, CommandLine, WorkingSetSize: mib * 2 ** 20, PrivatePageCount: (mib / 2) * 2 ** 20 });

test("treeMemory sums the app's own tree by group, and never a fake CLI or another instance", () => {
  const rows = [
    row(1, 0, "explorer.exe", "explorer.exe", 50),
    row(100, 1, "sequence.exe", "sequence.exe --remote-debugging-port=0", 80),
    row(101, 100, "sequence.exe", "sequence.exe --type=renderer --lang=en", 120),
    row(102, 100, "sequence.exe", "sequence.exe --type=gpu-process", 60),
    row(103, 100, "sequence.exe", "sequence.exe --type=utility --utility-sub-type=network", 20),
    row(104, 100, "seq-bridge.exe", "seq-bridge.exe", 10),
    row(105, 104, "seqd.exe", "seqd.exe usage summary", 4),
    // Not Nova: the fake agent CLI and its shell under the bridge.
    row(106, 104, "cmd.exe", "cmd /c claude.cmd", 3),
    row(107, 106, "python.exe", "python fake-claude", 15),
    // macOS names a process by its full path: a throwaway profile's folder says "nova" but the program is a fake CLI.
    row(108, 104, "/private/var/folders/x/nova-perf-app-1/bin/claude", "claude -p", 9),
    // Another copy of the app (the person's own) with the same names: outside the tree.
    row(200, 1, "sequence.exe", "sequence.exe", 300),
    row(201, 200, "sequence.exe", "sequence.exe --type=renderer", 400),
    row(202, 200, "seq-bridge.exe", "seq-bridge.exe", 40),
  ];
  const m = treeMemory(rows, 100);
  assert.equal(m.n, 6);
  assert.equal(m.ws, 80 + 120 + 60 + 20 + 10 + 4);
  assert.equal(m.priv, m.ws / 2);
  assert.deepEqual(Object.fromEntries(Object.entries(m.groups).map(([g, s]) => [g, s.ws])), { browser: 80, renderer: 120, gpu: 60, utility: 20, bridge: 10, seqd: 4 });
  // Positive control: the same rows from the other instance's root are that instance alone.
  assert.equal(treeMemory(rows, 200).ws, 740);
  assert.equal(groupOf(rows[8]), null);
  assert.equal(groupOf({ Name: "/Applications/Nova.app/Contents/Frameworks/Nova Helper (Renderer).app/Contents/MacOS/Nova Helper (Renderer)", CommandLine: "--type=renderer" }), "renderer");
  assert.equal(groupOf({ Name: "/tmp/stage/Nova.app/Contents/MacOS/seqd", CommandLine: "seqd usage summary" }), "seqd");
});

const report = (metrics, extra = {}) => ({
  at: "2026-12-17T00:00:00.000Z",
  commit: "abc",
  dirty: false,
  machine: { host: "test", cpus: 4, total_ram_gb: 8, samples: [{ section: "size", free_ram_gb: 2, cpu_busy_pct: 10, builds: 0 }] },
  metrics,
  how: { size: "planted" },
  skipped: {},
  warnings: [],
  ...extra,
});
const metric = (value, unit, more = {}) => ({ value, min: value, max: value, spread: 0, n: 1, unit, noisy: false, runs: [value], ...more });

test("parsePs reads ps's columns, keeps a name with spaces whole and skips what is not a row", () => {
  const stat = [
    "    1     0  1024 /sbin/launchd",
    "  812     1 81920 /Applications/Nova.app/Contents/Frameworks/Nova Helper (Renderer).app/Contents/MacOS/Nova Helper (Renderer)",
    " 4213   812  2048 seqd",
    "garbage line",
    "",
  ].join("\n");
  const args = ["    1 /sbin/launchd", "  812 /Applications/Nova.app/.../Nova Helper (Renderer) --type=renderer --lang=en", " 4213 seqd usage summary", "  99"].join("\n");
  assert.deepEqual(parsePs(stat, args), [
    { ProcessId: 1, ParentProcessId: 0, Name: "/sbin/launchd", CommandLine: "/sbin/launchd", WorkingSetSize: 1024 * 1024, PrivatePageCount: 1024 * 1024 },
    { ProcessId: 812, ParentProcessId: 1, Name: "/Applications/Nova.app/Contents/Frameworks/Nova Helper (Renderer).app/Contents/MacOS/Nova Helper (Renderer)", CommandLine: "/Applications/Nova.app/.../Nova Helper (Renderer) --type=renderer --lang=en", WorkingSetSize: 81920 * 1024, PrivatePageCount: 81920 * 1024 },
    { ProcessId: 4213, ParentProcessId: 812, Name: "seqd", CommandLine: "seqd usage summary", WorkingSetSize: 2048 * 1024, PrivatePageCount: 2048 * 1024 },
  ]);
  // What it reads feeds the tree sum: the renderer and seqd under 812, launchd outside it.
  const m = treeMemory(parsePs(stat, args), 812);
  assert.deepEqual(Object.keys(m.groups).sort(), ["renderer", "seqd"]);
  assert.deepEqual(parsePs("", ""), []);
});

test("staging that fails leaves its temp folder for cleanup, never behind", () => {
  const root = tmp();
  const report = { cleanup: [] };
  try {
    fs.mkdirSync(path.join(root, "desktop"));
    // A package step that starts writing and then fails, as a copy that runs out of disk does.
    fs.writeFileSync(path.join(root, "desktop", "package.mjs"), "import fs from 'node:fs'; fs.mkdirSync(process.argv[2], { recursive: true }); fs.writeFileSync(process.argv[2] + '/half', 'x'); process.exit(3);\n");
    assert.throws(() => stage({ root, bridge: process.execPath, seqd: process.execPath }, report), /package\.mjs exited 3/);
    assert.equal(report.cleanup.length, 1, "the folder is registered before the copy");
    assert.ok(fs.existsSync(path.join(report.cleanup[0], "Nova", "half")), "and it is the folder the copy wrote into");
  } finally {
    for (const d of [root, ...report.cleanup]) fs.rmSync(d, { recursive: true, force: true });
  }
});

test("compare gives the change in percent, and a metric on one side only is n/a, not a change", () => {
  const base = report({ "size.a": metric(1000, "bytes"), "app.t": metric(200, "ms", { noisy: true }), "gone.x": metric(5, "ms") });
  const now = report({ "size.a": metric(900, "bytes"), "app.t": metric(250, "ms"), "new.y": metric(7, "ms") });
  const rows = Object.fromEntries(compare(base, now).map((r) => [r.metric, r]));
  assert.equal(rows["size.a"].change, -10);
  assert.equal(rows["app.t"].change, 25);
  assert.deepEqual([rows["gone.x"].after, rows["gone.x"].change], [null, null]);
  assert.deepEqual([rows["new.y"].before, rows["new.y"].change], [null, null]);
  // A change measured on a noisy side is flagged; a steady one is not.
  assert.deepEqual([rows["app.t"].noisy, rows["size.a"].noisy], [true, false]);
  const md = renderMarkdown(now, base);
  assert.match(md, /\| size\.a \| 1,000 \| 900 \| -10% \| bytes \| {2}\|/);
  assert.match(md, /\| app\.t \| 200 \| 250 \| \+25% \| ms \| noisy \|/);
  assert.match(md, /\| gone\.x \| 5 \| n\/a \| n\/a \| ms \| {2}\|/);
});

test("the table flags a noisy metric and leaves a steady one unflagged", () => {
  const md = renderMarkdown(report({
    "app.noisy": metric(100, "ms", { min: 90, max: 200, spread: 1.1, n: 5, noisy: true }),
    "app.steady": metric(100, "ms", { min: 98, max: 103, spread: 0.05, n: 5 }),
  }));
  assert.match(md, /\| app\.noisy \| 100 \| 90 \| 200 \| 110% \| 5 \| ms \| noisy \|/);
  assert.match(md, /\| app\.steady \| 100 \| 98 \| 103 \| 5% \| 5 \| ms \| {2}\|/);
});

test("--root measures that checkout, not the harness's, and refuses a folder that is not one", () => {
  const repo = tmp();
  try {
    // Sealed from the global git config: no signing, no hooks, whatever the machine running the test has set.
    const sealed = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", `core.hooksPath=${path.join(repo, ".no-hooks")}`];
    const git = (...a) => spawnSync("git", [...sealed, ...a], { cwd: repo, encoding: "utf8", windowsHide: true });
    fs.mkdirSync(path.join(repo, "crates", "planted", "src"), { recursive: true });
    fs.writeFileSync(path.join(repo, "crates", "planted", "src", "lib.rs"), "fn a() {}\n\nfn b() {}\nfn c() {}\n");
    assert.equal(git("init", "-q").status, 0);
    git("add", "crates");
    assert.equal(git("commit", "-qm", "planted").status, 0);
    const sha = git("rev-parse", "HEAD").stdout.trim();
    const json = path.join(repo, "out", "r.json");
    const cli = (...a) => spawnSync(process.execPath, [path.join(ROOT, "scripts", "perf-report.mjs"), ...a], { encoding: "utf8", windowsHide: true });
    const ok = cli("--root", repo, "--only", "lines", "--json", json);
    assert.equal(ok.status, 0, ok.stderr);
    const r = JSON.parse(fs.readFileSync(json, "utf8"));
    assert.equal(r.commit, sha);
    assert.equal(r.dirty, false);
    assert.match(r.harness, /^[0-9a-f]{40}$/);
    assert.deepEqual(Object.fromEntries(Object.entries(r.metrics).map(([k, v]) => [k, v.value])), { "lines.crates/planted": 3, "lines.total": 3 });
    assert.equal(cli("--root", path.join(repo, "crates"), "--only", "lines", "--json", json).status, 2);
  } finally {
    fs.rmSync(repo, { recursive: true, force: true });
  }
});

test("the CLI writes a JSON and a table for the line count, and refuses an unknown section", () => {
  const dir = tmp();
  try {
    const json = path.join(dir, "r.json");
    const cli = (...a) => spawnSync(process.execPath, [path.join(ROOT, "scripts", "perf-report.mjs"), ...a], { cwd: ROOT, encoding: "utf8", windowsHide: true });
    const ok = cli("--only", "lines", "--json", json);
    assert.equal(ok.status, 0, ok.stderr);
    const r = JSON.parse(fs.readFileSync(json, "utf8"));
    assert.ok(r.metrics["lines.total"].value > 0);
    assert.match(r.commit, /^[0-9a-f]{40}$/);
    assert.match(fs.readFileSync(json.replace(/\.json$/, ".md"), "utf8"), /\| lines\.total \|/);
    assert.equal(cli("--only", "nope", "--json", json).status, 2);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
