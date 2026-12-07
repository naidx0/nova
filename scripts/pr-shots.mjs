#!/usr/bin/env node
// CI only: a pull request's screenshots, made by CI instead of uploaded by hand.
//
//   node scripts/pr-shots.mjs plan                   reads the pull request's body ($PR_BODY) for a fenced `shots` block
//   node scripts/pr-shots.mjs render <side> <dir>    renders the plan ($PLAN) with the app built in native/target/debug
//   node scripts/pr-shots.mjs publish <dir>          stores the rendered PNGs and writes the pull request's one comment
//
// The pull request names what to shoot, one per line, in its "Before and after" section:
//
//     ```shots
//     101
//     i-onboarding-name
//     tests/fixtures/shots/first-reply.txt
//     ```
//
// A line is a scene id (what `sequence --scene` takes) or the path of a real-app script (the steps of
// native/app/src/script.rs, a .txt file in the repository). CI renders each at the pull request's base and at its
// head, light and dark, at the default window size. A script runs the real window in a throwaway profile with the
// fake CLIs in shot mode (tests/fixtures/fake-bins), once per theme: CI sets the theme, so a script should not.
//
// Two workflows, so a fork is safe. `shots` runs on the pull request with a read-only token: it plans, renders and
// uploads the PNGs as an artifact. `shots publish` runs after it, from the default branch: it never checks out or runs
// the pull request's code, takes from the artifact only PNG files with the names this file gives them, commits them to
// refs/shots/pr-<n> (a ref outside refs/heads: not in the branch list) and links them by that commit in the comment.
// A pull request that closes without merging has its ref deleted; a merged one keeps its shots.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

export const MAX_SHOTS = 8;
export const THEMES = ["light", "dark"];
export const SIDES = ["base", "head"];
export const MARKER = "<!-- pr-shots -->";
/** Who the publisher writes as (the workflow's own token). It edits no one else's comment, whatever that starts with. */
export const BOT = "github-actions[bot]";
/** Where CI renders, as the comment says it. The contract test holds the workflow's runner to it. */
export const RENDERED_ON = "GitHub's Windows runner, with its software renderer";
/** The after cell of a pair whose base and head are the same bytes: the change drew nothing different there. */
export const NO_DIFFERENCE = "no difference: the same image as before, byte for byte";
const SCENE = /^[A-Za-z0-9][A-Za-z0-9-]{0,39}$/;
const SCRIPT = /^[A-Za-z0-9_][A-Za-z0-9_.\/-]{0,119}\.txt$/;
/** The only files the publisher takes from an artifact: <shot>.<theme>.<side>.png. */
export const FILE = /^([a-z0-9][a-z0-9-]{0,63})\.(light|dark)\.(base|head)\.png$/;
const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const MAX_FILES = MAX_SHOTS * 6 * THEMES.length * SIDES.length;
const MAX_BYTES = 8 << 20;

/** The shots a pull request's body asks for: `{ shots: [{ kind: "scene", id } | { kind: "script", path }], errors }`.
 *  Every fenced block marked `shots` counts; one inside an HTML comment (the template's example) does not. */
export function parseShots(body) {
  const shots = [], errors = [], seen = new Set();
  const lines = String(body ?? "").replace(/<!--[\s\S]*?-->/g, (c) => c.replace(/[^\n]/g, "")).split(/\r?\n/);
  let fence = null;
  for (const [i, raw] of lines.entries()) {
    if (!fence) {
      const open = /^ {0,3}(`{3,}|~{3,})[ \t]*shots[ \t]*$/.exec(raw);
      if (open) fence = { mark: open[1], line: i + 1 };
      continue;
    }
    const close = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(raw);
    if (close && close[1][0] === fence.mark[0] && close[1].length >= fence.mark.length) { fence = null; continue; }
    const entry = raw.trim();
    if (!entry || entry.startsWith("#")) continue;
    const bad = (why) => errors.push(`line ${i + 1}: ${JSON.stringify(entry.slice(0, 60))} ${why}`);
    if (seen.has(entry)) continue;
    seen.add(entry);
    if (SCENE.test(entry)) shots.push({ kind: "scene", id: entry });
    else if (!SCRIPT.test(entry)) bad("is not a scene id or the path of a .txt script in the repository");
    else if (entry.split("/").some((part) => part === ".." || part === "." || part === "")) bad("is not a plain path in the repository");
    else shots.push({ kind: "script", path: entry });
  }
  if (fence) errors.push(`line ${fence.line}: the shots block is never closed`);
  if (shots.length > MAX_SHOTS) errors.push(`${shots.length} shots: at most ${MAX_SHOTS} in one pull request`);
  return { shots, errors };
}

/** A script's name in file names: its file name, lowercased, without `.txt`. */
export const scriptName = (p) => path.posix.basename(p, ".txt").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 40) || "script";

/** What `plan` decides for an event: `{ render, plan, errors }`. A closed pull request and an edit that left the
 *  shots block as it was render nothing. `read(path)` gives a script's text, or null when the file is not there. */
export function plan({ body, action, oldBody, read }) {
  const { shots, errors } = parseShots(body);
  for (const s of shots.filter((s) => s.kind === "script")) {
    const text = read(s.path);
    if (text === null) errors.push(`${s.path}: no such script in this pull request`);
    else s.text = text;
  }
  const same = action === "edited" && (oldBody === null || JSON.stringify(parseShots(oldBody).shots) === JSON.stringify(parseShots(body).shots));
  const render = errors.length === 0 && shots.length > 0 && action !== "closed" && !same;
  return { render, plan: { shots }, errors };
}

const sh = (cmd, args, opts = {}) => spawnSync(cmd, args, { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 26, ...opts });

/** Renders the plan with the app in `bin`: `<dir>/<shot>.<theme>.<side>.png`. Returns what failed. */
export function render({ plan, side, dir, repo, bin, run = sh, log = console.log }) {
  fs.mkdirSync(dir, { recursive: true });
  const failed = [];
  for (const s of plan.shots) {
    for (const theme of THEMES) {
      if (s.kind === "scene") {
        const out = path.join(dir, `${s.id.toLowerCase()}.${theme}.${side}.png`);
        const r = run(bin, ["--scene", s.id, "--theme", theme, "--chrome", "mac", "--shot", out], { cwd: repo, timeout: 180_000 });
        if (r.status !== 0 || !fs.existsSync(out)) failed.push(`scene ${s.id} (${theme}): ${String(r.stderr || r.error || `exit ${r.status}`).trim().split("\n").pop()}`);
        else log(`${path.basename(out)}`);
        continue;
      }
      const world = fs.mkdtempSync(path.join(os.tmpdir(), "pr-shots-"));
      try {
        const env = scriptWorld({ world, repo, text: `theme ${theme}\nwait 300\n${s.text}\n`, base: process.env });
        const r = run(bin, [], { cwd: repo, env, timeout: 240_000 });
        const made = fs.readdirSync(path.join(world, "out")).filter((f) => f.endsWith(".png"));
        if (r.status !== 0 || made.length === 0) failed.push(`script ${s.path} (${theme}): ${String(r.stderr || r.error || `exit ${r.status}`).trim().split("\n").pop() || "no shot"}`);
        for (const f of made) {
          const name = `${scriptName(s.path)}-${path.basename(f, ".png").toLowerCase().replace(/[^a-z0-9]+/g, "-")}`.slice(0, 64).replace(/-+$/, "");
          fs.copyFileSync(path.join(world, "out", f), path.join(dir, `${name}.${theme}.${side}.png`));
          log(`${name}.${theme}.${side}.png`);
        }
      } finally { fs.rmSync(world, { recursive: true, force: true, maxRetries: 3 }); }
    }
  }
  return failed;
}

/** The scene the tile check draws: a chat, whose list anchored to its end once settled over its first frames. */
export const SEAM_SCENE = "201lv";
/** A quarter of the window's tile (px): the check's second drawing, its tile edges where the first had none. */
export const SEAM_TILE = "702x432";

/** The pixels of an 8-bit RGB or RGBA PNG, as the app saves its shots: `{ width, height, channels, data }`. */
export function pngPixels(buf) {
  if (buf.length < 8 || !buf.subarray(0, 8).equals(PNG)) throw new Error("not a PNG");
  let at = 8, ihdr = null;
  const idat = [];
  while (at + 8 <= buf.length) {
    const len = buf.readUInt32BE(at), type = buf.toString("latin1", at + 4, at + 8), body = buf.subarray(at + 8, at + 8 + len);
    if (type === "IHDR") ihdr = body;
    else if (type === "IDAT") idat.push(body);
    else if (type === "IEND") break;
    at += 12 + len;
  }
  if (!ihdr) throw new Error("not a PNG: no header");
  const width = ihdr.readUInt32BE(0), height = ihdr.readUInt32BE(4), [depth, color, , , interlace] = ihdr.subarray(8, 13);
  const channels = { 2: 3, 6: 4 }[color];
  if (depth !== 8 || !channels || interlace) throw new Error(`a PNG of depth ${depth}, colour type ${color}${interlace ? ", interlaced" : ""}: not one the app saves`);
  const raw = zlib.inflateSync(Buffer.concat(idat)), stride = width * channels, data = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)], row = y * (stride + 1) + 1, o = y * stride;
    if (f > 4) throw new Error(`row ${y}: no PNG filter ${f}`);
    for (let i = 0; i < stride; i++) {
      const a = i >= channels ? data[o + i - channels] : 0, b = y ? data[o - stride + i] : 0, c = y && i >= channels ? data[o - stride + i - channels] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      data[o + i] = (raw[row + i] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f]) & 255;
    }
  }
  return { width, height, channels, data };
}

/** How many pixels of two drawings of a scene differ by more than `level` in a colour, more than `margin` px from every
 *  tile edge of `tile` (px). Text a tile edge cuts is rasterized a little differently on each side of it, within a glyph
 *  of the edge; a seam moves what a tile draws, far from its edges too. Drawings of different sizes differ everywhere. */
export function seamPixels(a, b, { tile = SEAM_TILE.split("x").map(Number), margin = 24, level = 32 } = {}) {
  if (a.width !== b.width || a.height !== b.height) return Math.max(a.width * a.height, b.width * b.height);
  const far = (v, t) => Math.min(v % t, t - (v % t)) > margin;
  let n = 0;
  for (let y = 0; y < a.height; y++) {
    if (!far(y, tile[1])) continue;
    for (let x = 0; x < a.width; x++) {
      if (!far(x, tile[0])) continue;
      const i = (y * a.width + x) * a.channels, j = (y * b.width + x) * b.channels;
      if (Math.abs(a.data[i] - b.data[j]) > level || Math.abs(a.data[i + 1] - b.data[j + 1]) > level || Math.abs(a.data[i + 2] - b.data[j + 2]) > level) n++;
    }
  }
  return n;
}

/** The tile check: `bin` draws the scene in window tiles and in quarter tiles, and the two must match away from the
 *  quarter tiles' edges ([`seamPixels`]). A tile drawn unlike its neighbours (a seam) moves with the tile edges, so a
 *  seam makes them differ. The control draws both with a seam planted on purpose (SEQUENCE_SHOT_SEAM=1: the shot build
 *  draws the first tile off) and must find it, or the check proves nothing. It once drew with no settling frames and
 *  relied on the chat's list settling late; once the list drew settled from its first frame, the control found
 *  nothing. Returns what is wrong. */
export function seam({ bin, dir, repo, run = sh, log = console.log }) {
  fs.mkdirSync(dir, { recursive: true });
  const problems = [];
  const draw = (name, env) => {
    const out = path.join(dir, `${name}.png`);
    const r = run(bin, ["--scene", SEAM_SCENE, "--theme", "light", "--chrome", "mac", "--shot", out], { cwd: repo, timeout: 180_000, env: { ...process.env, ...env } });
    if (r.status === 0 && fs.existsSync(out)) return pngPixels(fs.readFileSync(out));
    problems.push(`${name}: ${String(r.stderr || r.error || `exit ${r.status}`).trim().split("\n").pop()}`);
    return null;
  };
  const differ = (tag, env) => {
    const [a, b] = [draw(`${tag}-tiles`, env), draw(`${tag}-quarters`, { ...env, SEQUENCE_SHOT_TILE: SEAM_TILE })];
    if (!a || !b) return null;
    const n = seamPixels(a, b);
    log(`${tag}: ${n} pixels of ${a.width * a.height} differ away from the tile edges`);
    return n;
  };
  if (differ("settled", { SEQUENCE_SHOT_SETTLE: "" }) > 0) problems.push(`${SEAM_SCENE}: its window tiles and quarter tiles differ: a tile is drawn unlike its neighbours`);
  if (differ("control", { SEQUENCE_SHOT_SEAM: "1" }) === 0) problems.push(`${SEAM_SCENE}: the control, drawn with no settling frames, found no seam: the check proves nothing`);
  return problems;
}

/** A throwaway profile for one scripted run of the real app, as tests/fixtures/README.md builds it: its own data, its
 *  own home with the fake CLIs signed in, and a PATH that holds the fakes under the CLIs' names. Returns the env. */
export function scriptWorld({ world, repo, text, base }) {
  const win = process.platform === "win32";
  const fwd = (p) => p.split(path.sep).join("/");
  for (const d of ["bin", "data", "out", "home/.claude", "home/.codex", "Studio"]) fs.mkdirSync(path.join(world, d), { recursive: true });
  for (const cli of ["claude", "codex"]) {
    fs.writeFileSync(path.join(world, "home", `.${cli}`, ".signed-in"), "");
    const fake = path.join(repo, "tests", "fixtures", "fake-bins", `fake-${cli}`);
    if (win) fs.writeFileSync(path.join(world, "bin", `${cli}.cmd`), `@echo off\r\npython "${fwd(fake)}" %*\r\n`);
    else fs.symlinkSync(fake, path.join(world, "bin", cli));
  }
  fs.writeFileSync(path.join(world, "data", "ui-settings.json"), '{"onboarded":true}');
  fs.writeFileSync(path.join(world, "script.txt"), text);
  const home = path.join(world, "home");
  const python = sh(win ? "where" : "which", [win ? "python" : "python3"]).stdout.split(/\r?\n/)[0];
  const system = win ? [path.join(base.SystemRoot ?? "C:\\Windows", "System32"), base.SystemRoot ?? "C:\\Windows"] : ["/usr/bin", "/bin"];
  return {
    ...base,
    HOME: home, USERPROFILE: home, APPDATA: path.join(home, "AppData", "Roaming"), LOCALAPPDATA: path.join(home, "AppData", "Local"),
    PATH: [path.join(world, "bin"), python && path.dirname(python), ...system].filter(Boolean).join(path.delimiter),
    FAKE_SHOT: "1",
    SEQUENCE_DEBUG_PROFILE: fwd(world), SEQUENCE_DATA: fwd(path.join(world, "data")),
    SEQUENCE_SCRIPT: fwd(path.join(world, "script.txt")), SEQUENCE_SCRIPT_OUT: fwd(path.join(world, "out")),
  };
}

/** The PNGs of an artifact folder the publisher may store: top-level regular files, named as `render` names them,
 *  that start as a PNG does and are no larger than a screenshot. Everything else is left where it is, unread. */
export function validFiles(dir) {
  let names = [];
  try { names = fs.readdirSync(dir).sort(); } catch { return { files: [], skipped: [] }; }
  const files = [], skipped = [];
  for (const name of names) {
    const p = path.join(dir, name);
    const st = fs.lstatSync(p);
    const ok = FILE.test(name) && st.isFile() && st.size > PNG.length && st.size <= MAX_BYTES && files.length < MAX_FILES && fs.readFileSync(p).subarray(0, PNG.length).equals(PNG);
    (ok ? files : skipped).push(name);
  }
  return { files, skipped };
}

/** The comment: a before/after table per shot, light and dark, every image pinned to `commit`. A pair in `same`
 *  (`<shot>.<theme>`, its base and head the same bytes) says so instead of showing the after. */
export function comment({ repo, commit, files, base, head, same = [] }) {
  const url = (f) => `https://raw.githubusercontent.com/${repo}/${commit}/${f}`;
  const shots = [...new Set(files.map((f) => FILE.exec(f)[1]))].sort();
  const cell = (shot, theme, side) => {
    const f = `${shot}.${theme}.${side}.png`;
    if (side === "head" && same.includes(`${shot}.${theme}`)) return NO_DIFFERENCE;
    return files.includes(f) ? `![${shot}, ${theme}, ${side === "base" ? "before" : "after"}](${url(f)})` : side === "base" ? "not in the base" : "not rendered";
  };
  const out = [MARKER, "### Shots", "", `Rendered by CI on ${RENDERED_ON}, at the default window size. Before is \`${base}\`, after is this pull request at ${head.slice(0, 9)}.`];
  for (const shot of shots) {
    out.push("", `**${shot}**`, "", "| | Before | After |", "| --- | --- | --- |");
    for (const theme of THEMES) out.push(`| ${theme === "light" ? "Light" : "Dark"} | ${cell(shot, theme, "base")} | ${cell(shot, theme, "head")} |`);
  }
  return out.join("\n") + "\n";
}

/** The publisher. `api(method, path, body)` calls GitHub and returns the parsed answer, or null for a 404 or 422.
 *  Returns what it did, for the log and the tests. */
export function publish({ api, repo, headSha, headOwner, headBranch, dir }) {
  const pulls = api("GET", `repos/${repo}/pulls?state=all&head=${encodeURIComponent(`${headOwner}:${headBranch}`)}&per_page=100`) ?? [];
  const pr = pulls.find((p) => p.head?.sha === headSha);
  if (!pr) return { did: "nothing", why: "no pull request is at this commit: a newer push publishes its own" };
  const ref = `shots/pr-${pr.number}`;
  if (pr.state === "closed") {
    if (pr.merged_at) return { did: "nothing", why: `#${pr.number} merged: its shots stay` };
    api("DELETE", `repos/${repo}/git/refs/${ref}`);
    return { did: "pruned", ref: `refs/${ref}`, pr: pr.number };
  }
  const { files, skipped } = validFiles(dir);
  if (!files.length) return { did: "nothing", why: "the run rendered nothing", skipped };
  const tree = files.map((f) => ({
    path: f, mode: "100644", type: "blob",
    sha: api("POST", `repos/${repo}/git/blobs`, { encoding: "base64", content: fs.readFileSync(path.join(dir, f)).toString("base64") }).sha,
  }));
  const old = api("GET", `repos/${repo}/git/ref/${ref}`);
  const parents = old?.object?.sha ? [old.object.sha] : [];
  const made = api("POST", `repos/${repo}/git/commits`, { message: `Shots for #${pr.number} at ${headSha.slice(0, 9)}`, tree: api("POST", `repos/${repo}/git/trees`, { tree }).sha, parents });
  if (parents.length) api("PATCH", `repos/${repo}/git/refs/${ref}`, { sha: made.sha });
  else api("POST", `repos/${repo}/git/refs`, { ref: `refs/${ref}`, sha: made.sha });
  const bytes = (f) => fs.readFileSync(path.join(dir, f));
  const same = files.filter((f) => f.endsWith(".base.png")).map((f) => f.slice(0, -".base.png".length))
    .filter((k) => files.includes(`${k}.head.png`) && bytes(`${k}.base.png`).equals(bytes(`${k}.head.png`)));
  const body = comment({ repo, commit: made.sha, files, base: pr.base.ref, head: headSha, same });
  const mine = (api("GET", `repos/${repo}/issues/${pr.number}/comments?per_page=100`) ?? []).find((c) => c.user?.login === BOT && String(c.body ?? "").startsWith(MARKER));
  if (mine) api("PATCH", `repos/${repo}/issues/comments/${mine.id}`, { body });
  else api("POST", `repos/${repo}/issues/${pr.number}/comments`, { body });
  return { did: "published", ref: `refs/${ref}`, commit: made.sha, pr: pr.number, files, skipped, comment: mine ? "updated" : "created" };
}

/** GitHub through the `gh` CLI (on every runner), authenticated by $GH_TOKEN. */
function gh(method, route, body) {
  const args = ["api", "-X", method, route];
  let input;
  if (body !== undefined) { args.push("--input", "-"); input = JSON.stringify(body); }
  const r = sh("gh", args, { input });
  if (r.status !== 0) {
    if (/HTTP 404|HTTP 422/.test(r.stderr)) return null;
    throw new Error(`gh api ${method} ${route.split("?")[0]} failed: ${r.stderr.trim().split("\n").pop()}`);
  }
  return r.stdout.trim() ? JSON.parse(r.stdout) : {};
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, a, b] = process.argv.slice(2);
  const env = process.env;
  const output = (k, v) => { if (env.GITHUB_OUTPUT) fs.appendFileSync(env.GITHUB_OUTPUT, `${k}=${v}\n`); };
  if (cmd === "plan") {
    const read = (p) => { try { return fs.readFileSync(path.join(process.cwd(), p), "utf8"); } catch { return null; } };
    const got = plan({ body: env.PR_BODY ?? "", action: env.ACTION ?? "", oldBody: env.BODY_EDITED === "true" ? env.OLD_BODY ?? "" : null, read });
    for (const e of got.errors) console.error(`shots: ${e}`);
    console.log(got.errors.length ? "the shots block has errors" : got.render ? `render: ${got.plan.shots.map((s) => s.id ?? s.path).join(", ")}` : "nothing to render");
    output("render", got.render);
    output("plan", JSON.stringify(got.plan));
    process.exit(got.errors.length ? 1 : 0);
  } else if (cmd === "render" && SIDES.includes(a) && b) {
    const repo = process.cwd();
    const bin = path.join(repo, "native", "target", "debug", process.platform === "win32" ? "sequence.exe" : "sequence");
    const failed = render({ plan: JSON.parse(env.PLAN), side: a, dir: path.resolve(b), repo, bin });
    for (const f of failed) console.log(`${a === "head" ? "failed" : "not in the base"}: ${f}`);
    // The base may not have a scene this pull request adds: its column says so. The head must render everything.
    process.exit(a === "head" && failed.length ? 1 : 0);
  } else if (cmd === "seam" && a) {
    const repo = process.cwd();
    const bin = path.join(repo, "native", "target", "debug", process.platform === "win32" ? "sequence.exe" : "sequence");
    const problems = seam({ bin, dir: path.resolve(a), repo });
    for (const p of problems) console.log(p);
    if (!problems.length) console.log(`${SEAM_SCENE}: its window tiles and quarter tiles match, and the control found its seam`);
    process.exit(problems.length ? 1 : 0);
  } else if (cmd === "publish" && a) {
    const did = publish({ api: gh, repo: env.REPO, headSha: env.HEAD_SHA, headOwner: env.HEAD_OWNER, headBranch: env.HEAD_BRANCH, dir: path.resolve(a) });
    console.log(JSON.stringify(did));
  } else {
    console.error("usage: node scripts/pr-shots.mjs plan | render base|head <dir> | seam <dir> | publish <dir>");
    process.exit(2);
  }
}
