// Run: node --test scripts/pr-shots.test.mjs
// scripts/pr-shots.mjs: the `shots` block of a pull request's body is read strictly, the renderer runs the app as the
// how-to says, and the publisher takes only PNG files by name from an artifact, stores them outside the branch list
// and keeps one comment per pull request.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";
import { parseShots, plan, render, scriptName, scriptWorld, seam, seamPixels, pngPixels, validFiles, comment, publish, BOT, MARKER, MAX_SHOTS, NO_DIFFERENCE, RENDERED_ON, SEAM_SCENE, SEAM_TILE } from "./pr-shots.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "pr-shots.mjs");
const F = "```";
const block = (...lines) => [`${F}shots`, ...lines, F].join("\n");
const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), "pr-shots-test-"));
const PNG = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), Buffer.from("rest of a png")]);

test("the shots block: scene ids and script paths, one a line; comments, blank lines and repeats are skipped", () => {
  const body = ["## Before and after", "", block("101", "", "# the first run", "i-onboarding-name", "tests/fixtures/shots/home.txt", "101"), "", "## Why"].join("\n");
  assert.deepEqual(parseShots(body), {
    shots: [{ kind: "scene", id: "101" }, { kind: "scene", id: "i-onboarding-name" }, { kind: "script", path: "tests/fixtures/shots/home.txt" }],
    errors: [],
  });
  // Tildes, a longer fence, CRLF, and two blocks in one body.
  assert.deepEqual(parseShots(`~~~~shots\r\n013\r\n~~~~\r\ntext\r\n${F} shots \r\n014\r\n${F}\r\n`).shots.map((s) => s.id), ["013", "014"]);
  // No block, another language's block, and the template's example inside an HTML comment name nothing.
  for (const none of ["", null, "no block here", `${F}sh\n101\n${F}`, `${F}shotsx\n101\n${F}`, `<!-- Name what CI should shoot:\n${block("101")}\n-->`]) {
    assert.deepEqual(parseShots(none), { shots: [], errors: [] }, String(none));
  }
  assert.deepEqual(parseShots(`<!-- a -->\n${block("102")}\n<!-- ${block("103")} -->`).shots, [{ kind: "scene", id: "102" }], "only the comment is left out");
});

test("planted bad blocks: each wrong line is named, and nothing wrong is rendered", () => {
  const bad = (line, why) => {
    const got = parseShots(block("101", line));
    assert.equal(got.errors.length, 1, `${line}: ${JSON.stringify(got)}`);
    assert.match(got.errors[0], why, line);
    assert.match(got.errors[0], /^line 3: /, "the line in the body");
    assert.deepEqual(got.shots, [{ kind: "scene", id: "101" }], `${line} is not a shot`);
  };
  const notShot = /is not a scene id or the path of a \.txt script/;
  bad("../../etc/passwd.txt", notShot);
  bad("tests/../../secrets.txt", /is not a plain path in the repository/);
  bad("tests//x.txt", /is not a plain path/);
  bad("./x.txt", notShot);
  bad("/etc/x.txt", notShot);
  bad("C:\\Windows\\x.txt", notShot);
  bad("scripts/run.sh", notShot);
  bad("101; rm -rf .", notShot);
  bad("$(whoami)", notShot);
  bad("`id`", notShot);
  bad("--scenes", notShot);
  bad("two words", notShot);
  bad("a".repeat(41), notShot);
  bad(`tests/${"a".repeat(130)}.txt`, notShot);
  assert.match(parseShots(`${F}shots\n101\n`).errors[0], /^line 1: the shots block is never closed$/);
  const many = parseShots(block(...Array.from({ length: MAX_SHOTS + 1 }, (_, i) => String(100 + i))));
  assert.match(many.errors[0], new RegExp(`^${MAX_SHOTS + 1} shots: at most ${MAX_SHOTS}`));
  assert.equal(scriptName("tests/fixtures/shots/First_Reply.txt"), "first-reply");
});

test("the plan: a body with shots renders; a closed pull request, an unchanged block and an error do not", () => {
  const files = { "tests/fixtures/shots/home.txt": "shot home\nquit\n" };
  const read = (p) => files[p] ?? null;
  const body = block("101", "tests/fixtures/shots/home.txt");
  const opened = plan({ body, action: "opened", oldBody: null, read });
  assert.equal(opened.render, true);
  assert.deepEqual(opened.plan.shots, [{ kind: "scene", id: "101" }, { kind: "script", path: "tests/fixtures/shots/home.txt", text: "shot home\nquit\n" }], "a script's steps travel with the plan: the base may not have the file");
  assert.equal(plan({ body, action: "synchronize", oldBody: null, read }).render, true, "a push");
  assert.equal(plan({ body, action: "closed", oldBody: null, read }).render, false);
  assert.equal(plan({ body: "no block", action: "opened", oldBody: null, read }).render, false);
  assert.equal(plan({ body, action: "edited", oldBody: null, read }).render, false, "the title changed, not the body");
  assert.equal(plan({ body, action: "edited", oldBody: `words\n${body}\nmore words`, read }).render, false, "the body changed around the block");
  assert.equal(plan({ body, action: "edited", oldBody: block("101"), read }).render, true, "the block changed");
  assert.equal(plan({ body, action: "edited", oldBody: "", read }).render, true, "the block is new");
  const missing = plan({ body: block("tests/fixtures/shots/gone.txt"), action: "opened", oldBody: null, read });
  assert.deepEqual([missing.render, missing.errors], [false, ["tests/fixtures/shots/gone.txt: no such script in this pull request"]]);
  // The command, as the workflow runs it.
  const dir = tmp();
  try {
    const out = path.join(dir, "out");
    const run = (env) => { fs.writeFileSync(out, ""); const p = spawnSync(process.execPath, [SCRIPT, "plan"], { cwd: ROOT, encoding: "utf8", windowsHide: true, env: { ...process.env, GITHUB_OUTPUT: out, ACTION: "opened", BODY_EDITED: "false", OLD_BODY: "", ...env } }); return { ...p, out: fs.readFileSync(out, "utf8") }; };
    const ok = run({ PR_BODY: block("101", "tests/fixtures/shots/home.txt") });
    assert.equal(ok.status, 0, ok.stderr);
    assert.match(ok.out, /^render=true\nplan=\{"shots":\[\{"kind":"scene","id":"101"\},\{"kind":"script","path":"tests\/fixtures\/shots\/home\.txt","text":"[^\n]*\}\]\}\n$/, "one line each");
    assert.match(run({ PR_BODY: "" }).out, /^render=false\n/);
    assert.match(run({ PR_BODY: block("101"), ACTION: "edited" }).out, /^render=false\n/, "an edit of the title");
    const wrong = run({ PR_BODY: block("101", "$(whoami)") });
    assert.equal(wrong.status, 1, "a bad block fails the job, where the author sees it");
    assert.match(wrong.stderr, /shots: line 3: /);
    assert.match(wrong.out, /^render=false\n/);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("the renderer: a scene per theme through --scene, a script per theme in a throwaway profile with the fakes; a failure is named", () => {
  const dir = tmp();
  try {
    const out = path.join(dir, "shots");
    const calls = [];
    const run = (bin, args, opts) => {
      calls.push({ bin, args, env: opts.env });
      if (args[0] === "--scene") {
        if (args[1] === "999") return { status: 1, stderr: "no scene 999; known: 001, 002\n" };
        fs.writeFileSync(args[args.indexOf("--shot") + 1], PNG);
        return { status: 0, stderr: "" };
      }
      // The real window, driven by the script: it writes what the script's `shot` steps name.
      const e = opts.env;
      assert.match(fs.readFileSync(e.SEQUENCE_SCRIPT, "utf8"), /^theme (light|dark)\nwait 300\nshot Home Page\nquit\n\n$/, "CI sets the theme first");
      assert.equal(e.FAKE_SHOT, "1");
      assert.equal(fs.readFileSync(path.join(e.SEQUENCE_DATA, "ui-settings.json"), "utf8"), '{"onboarded":true}');
      for (const k of ["HOME", "USERPROFILE", "SEQUENCE_DEBUG_PROFILE", "SEQUENCE_DATA", "SEQUENCE_SCRIPT_OUT"]) assert.ok(path.resolve(e[k]).startsWith(path.resolve(os.tmpdir())), `${k} is in the throwaway folder, never the runner's own`);
      assert.ok(fs.existsSync(path.join(e.HOME, ".claude", ".signed-in")) && fs.existsSync(path.join(e.HOME, ".codex", ".signed-in")));
      const bins = fs.readdirSync(e.PATH.split(path.delimiter)[0]).sort();
      assert.deepEqual(bins, process.platform === "win32" ? ["claude.cmd", "codex.cmd"] : ["claude", "codex"], "the fakes under the CLIs' names, first on PATH");
      fs.writeFileSync(path.join(e.SEQUENCE_SCRIPT_OUT, "Home Page.png"), PNG);
      return { status: 0, stderr: "" };
    };
    const shots = [{ kind: "scene", id: "101" }, { kind: "scene", id: "999" }, { kind: "script", path: "tests/fixtures/shots/First_Run.txt", text: "shot Home Page\nquit\n" }];
    const failed = render({ plan: { shots }, side: "head", dir: out, repo: ROOT, bin: "sequence", run, log: () => {} });
    assert.deepEqual(failed, ["scene 999 (light): no scene 999; known: 001, 002", "scene 999 (dark): no scene 999; known: 001, 002"]);
    assert.deepEqual(fs.readdirSync(out).sort(), ["101.dark.head.png", "101.light.head.png", "first-run-home-page.dark.head.png", "first-run-home-page.light.head.png"]);
    assert.deepEqual(calls[0].args, ["--scene", "101", "--theme", "light", "--chrome", "mac", "--shot", path.join(out, "101.light.head.png")]);
    assert.deepEqual(validFiles(out).files.length, 4, "every name the renderer gives is one the publisher takes");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("from an artifact the publisher takes PNG files by name and nothing else", () => {
  const dir = tmp();
  try {
    const put = (name, data = PNG) => fs.writeFileSync(path.join(dir, name), data);
    put("101.light.head.png"); put("101.light.base.png"); put("first-run-home.dark.head.png");
    put("101.light.head.png.sh"); put("run.sh", "#!/bin/sh\n"); put("101.LIGHT.head.png"); put("101.light.main.png"); put("101.sepia.head.png");
    put("x y.light.head.png"); put("..light.head.png"); put("102.light.head.png", Buffer.from("<svg onload=alert(1)>")); put("103.light.head.png", Buffer.alloc(0));
    put("104.light.head.png", Buffer.concat([PNG, Buffer.alloc(8 << 20)]));
    fs.mkdirSync(path.join(dir, "105.light.head.png"));
    const got = validFiles(dir);
    assert.deepEqual(got.files, ["101.light.base.png", "101.light.head.png", "first-run-home.dark.head.png"]);
    // (A file system that folds case holds 101.LIGHT.head.png as the file above, so the count is not fixed.)
    for (const f of ["101.light.head.png.sh", "run.sh", "101.light.main.png", "101.sepia.head.png", "x y.light.head.png", "..light.head.png", "102.light.head.png", "103.light.head.png", "104.light.head.png", "105.light.head.png"]) assert.ok(got.skipped.includes(f), `${f} is left out`);
    assert.equal(got.files.length + got.skipped.length, fs.readdirSync(dir).length, "every entry is one or the other");
    assert.deepEqual(validFiles(path.join(dir, "none")), { files: [], skipped: [] }, "no artifact");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("the comment: one table per shot, light and dark, before and after, every image pinned to the commit", () => {
  const files = ["101.dark.base.png", "101.dark.head.png", "101.light.base.png", "101.light.head.png", "new-one.light.head.png", "new-one.dark.head.png"];
  const body = comment({ repo: "o/r", commit: "c".repeat(40), files, base: "main", head: "abcdef0123456789" });
  assert.ok(body.startsWith(`${MARKER}\n### Shots\n`));
  assert.ok(body.includes(`Rendered by CI on ${RENDERED_ON}, at the default window size. Before is \`main\`, after is this pull request at abcdef012.`));
  const raw = (f) => `https://raw.githubusercontent.com/o/r/${"c".repeat(40)}/${f}`;
  assert.ok(body.includes(`**101**\n\n| | Before | After |\n| --- | --- | --- |\n| Light | ![101, light, before](${raw("101.light.base.png")}) | ![101, light, after](${raw("101.light.head.png")}) |\n| Dark | ![101, dark, before](${raw("101.dark.base.png")}) | ![101, dark, after](${raw("101.dark.head.png")}) |`));
  assert.ok(body.includes(`**new-one**\n\n| | Before | After |\n| --- | --- | --- |\n| Light | not in the base | ![new-one, light, after](${raw("new-one.light.head.png")}) |`), "a scene the pull request adds has no before");
  assert.equal(body.match(/!\[/g).length, files.length);
  assert.doesNotMatch(body, /\u00b7/);
});

test("a pair whose before and after are the same bytes says no difference, so nobody reads it as proof", () => {
  const files = ["101.dark.base.png", "101.dark.head.png", "101.light.base.png", "101.light.head.png"];
  const body = comment({ repo: "o/r", commit: "c".repeat(40), files, base: "main", head: "abcdef0123456789", same: ["101.light"] });
  const raw = (f) => `https://raw.githubusercontent.com/o/r/${"c".repeat(40)}/${f}`;
  assert.ok(body.includes(`| Light | ![101, light, before](${raw("101.light.base.png")}) | ${NO_DIFFERENCE} |`), body);
  assert.ok(body.includes(`| Dark | ![101, dark, before](${raw("101.dark.base.png")}) | ![101, dark, after](${raw("101.dark.head.png")}) |`), "a pair that differs shows both");
  // The publisher compares the bytes it publishes: planted, one pair the same and one that differs by a byte.
  const dir = tmp();
  try {
    for (const f of ["101.light.base.png", "101.light.head.png", "101.dark.base.png"]) fs.writeFileSync(path.join(dir, f), PNG);
    fs.writeFileSync(path.join(dir, "101.dark.head.png"), Buffer.concat([PNG, Buffer.from("!")]));
    const gh = github({ pulls: [pr()] });
    published(gh, dir);
    const posted = gh.did("POST", /issues\/7\/comments$/)[0][2].body;
    assert.match(posted, new RegExp(`\\| Light \\| !\\[101, light, before\\]\\([^)]+\\) \\| ${NO_DIFFERENCE} \\|`));
    assert.match(posted, /\| Dark \| !\[101, dark, before\]\([^)]+\) \| !\[101, dark, after\]/);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

/** A PNG of `w` by `h` RGB pixels from `at(x, y)`, its rows filtered each of the five ways in turn, as an encoder
 *  picks per row (CRCs left 0: the reader does not check them). */
function png(w, h, at) {
  const px = Buffer.alloc(w * h * 3), stride = w * 3, rows = [];
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) at(x, y).forEach((v, c) => (px[(y * w + x) * 3 + c] = v));
  for (let y = 0; y < h; y++) {
    const f = y % 5, out = Buffer.alloc(stride + 1), o = y * stride;
    out[0] = f;
    for (let i = 0; i < stride; i++) {
      const a = i >= 3 ? px[o + i - 3] : 0, b = y ? px[o - stride + i] : 0, c = y && i >= 3 ? px[o - stride + i - 3] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      out[1 + i] = (px[o + i] - [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f]) & 255;
    }
    rows.push(out);
  }
  const chunk = (type, body) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(body.length);
    return Buffer.concat([len, Buffer.from(type, "latin1"), body, Buffer.alloc(4)]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  return { bytes: Buffer.concat([PNG.subarray(0, 8), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(Buffer.concat(rows))), chunk("IEND", Buffer.alloc(0))]), px };
}
/** Text-like rows: what a shift moves shows. */
const lines = (x, y) => (((y >> 3) + (x >> 4)) % 3 ? [250, 250, 250] : [20, 20, 30]);

test("the PNG reader gives back the pixels of every row filter, and refuses a PNG the app does not save", () => {
  const { bytes, px } = png(37, 11, (x, y) => [(x * 7) & 255, (y * 23) & 255, (x * y) & 255]);
  const got = pngPixels(bytes);
  assert.deepEqual([got.width, got.height, got.channels], [37, 11, 3]);
  assert.ok(got.data.equals(px));
  const deep = Buffer.from(bytes);
  deep[8 + 8 + 8] = 16; // IHDR's bit depth
  assert.throws(() => pngPixels(deep), /depth 16/);
  assert.throws(() => pngPixels(Buffer.from("not a png")), /not a PNG/);
});

test("a seam is a pixel that differs far from every tile edge: text a tile edge cuts and faint noise are not", () => {
  const opts = { tile: [100, 60], margin: 6, level: 32 };
  const base = pngPixels(png(300, 180, lines).bytes);
  const like = (at) => pngPixels(png(300, 180, at).bytes);
  assert.equal(seamPixels(base, like(lines), opts), 0, "the same drawing");
  // Planted: a glyph a tile edge cuts, rasterized differently on its side of the edge (within the margin).
  assert.equal(seamPixels(base, like((x, y) => (x >= 100 && x < 105 && y > 20 && y < 40 ? [128, 128, 128] : lines(x, y))), opts), 0, "text at a tile edge");
  assert.equal(seamPixels(base, like((x, y) => lines(x, y).map((v) => v + 2)), opts), 0, "faint noise");
  // Planted: a strip of a tile drawn a line higher than its neighbours.
  const shifted = like((x, y) => (x >= 120 && x < 190 && y >= 70 && y < 110 ? lines(x, y + 8) : lines(x, y)));
  assert.ok(seamPixels(base, shifted, opts) > 100, "a strip drawn shifted");
  assert.equal(seamPixels(base, pngPixels(png(299, 180, lines).bytes), opts), 300 * 180, "a drawing of another size differs everywhere");
});

test("the tile check: a scene drawn in window tiles and in quarter tiles must match, and its control must find a seam", () => {
  const dir = tmp();
  try {
    const whole = png(800, 500, lines).bytes;
    const shifted = png(800, 500, (x, y) => (x >= 100 && x < 600 && y >= 100 && y < 300 ? lines(x, y + 8) : lines(x, y))).bytes;
    // A planted app: what it draws for a tiling, as the env asks for it. `seam` draws the quarters shifted; `plants`
    // draws them shifted when the control asks for a seam (SEQUENCE_SHOT_SEAM=1). Drawn with no settling frames it is
    // the same as settled, as 201lv is now that its list draws settled from its first frame.
    const app = ({ seam = false, plants = true }) => (bin, args, opts) => {
      const quarters = opts.env.SEQUENCE_SHOT_TILE === SEAM_TILE, asked = opts.env.SEQUENCE_SHOT_SEAM === "1";
      assert.deepEqual(args.slice(0, 2), ["--scene", SEAM_SCENE]);
      fs.writeFileSync(args.at(-1), quarters && (seam || (plants && asked)) ? shifted : whole);
      return { status: 0 };
    };
    const check = (a) => seam({ bin: "app", dir, repo: ROOT, run: a, log: () => {} });
    assert.deepEqual(check(app({})), [], "negative: the tiles agree, and the control's planted seam is found though the scene settles at once");
    assert.match(check(app({ seam: true })).join("\n"), /quarter tiles differ/, "positive: a seam fails the check");
    assert.match(check(app({ plants: false })).join("\n"), /control/, "a control that finds no seam proves nothing");
    const broken = (bin, args) => ({ status: 1, stderr: `no scene ${args[1]}` });
    assert.match(check(broken).join("\n"), /no scene/, "a render that fails says why");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

/** A GitHub that records what the publisher asks of it. */
function github({ pulls, ref = null, comments = [] }) {
  const calls = [];
  let n = 0;
  const api = (method, route, body) => {
    calls.push([method, route.split("?")[0], body]);
    if (route.startsWith("repos/o/r/pulls?")) return pulls;
    if (method === "GET" && route.startsWith("repos/o/r/git/ref/")) return ref;
    if (method === "GET" && /issues\/\d+\/comments/.test(route)) return comments;
    if (method === "POST" && /git\/(blobs|trees|commits)$/.test(route)) return { sha: `${route.split("/").pop()}${++n}` };
    return {};
  };
  return { api, calls, did: (m, re) => calls.filter(([method, route]) => method === m && re.test(route)) };
}
const pr = (over = {}) => ({ number: 7, state: "open", merged_at: null, head: { sha: "h".repeat(40) }, base: { ref: "main" }, ...over });
const published = (gh, dir) => publish({ api: gh.api, repo: "o/r", headSha: "h".repeat(40), headOwner: "fork", headBranch: "fix/a b", dir });

test("the publisher: a first run makes refs/shots/pr-<n> and the comment; a later one adds a commit and edits the comment in place", () => {
  const dir = tmp();
  try {
    for (const f of ["101.light.base.png", "evil.sh"]) fs.writeFileSync(path.join(dir, f), PNG);
    // The after differs from the before: a pair of the same bytes is not linked, it says no difference.
    fs.writeFileSync(path.join(dir, "101.light.head.png"), Buffer.concat([PNG, Buffer.from("!")]));
    const first = github({ pulls: [pr({ number: 3, head: { sha: "other" } }), pr()] });
    const a = published(first, dir);
    assert.deepEqual([a.did, a.ref, a.pr, a.comment, a.files, a.skipped], ["published", "refs/shots/pr-7", 7, "created", ["101.light.base.png", "101.light.head.png"], ["evil.sh"]]);
    assert.equal(first.calls[0][1], "repos/o/r/pulls", "the pull request is found by the run's own head");
    assert.match(first.calls[0][0] + " " + first.calls.map((c) => c[1]).join(" "), /^GET /);
    assert.equal(first.did("POST", /git\/blobs$/).length, 2, "only the PNGs are stored");
    const commit = first.did("POST", /git\/commits$/)[0][2];
    assert.deepEqual([commit.parents, commit.message], [[], `Shots for #7 at ${"h".repeat(9)}`]);
    assert.deepEqual(first.did("POST", /git\/refs$/)[0][2], { ref: "refs/shots/pr-7", sha: a.commit }, "a ref outside refs/heads");
    assert.equal(first.did("PATCH", /git\/refs/).length, 0);
    const posted = first.did("POST", /issues\/7\/comments$/)[0][2].body;
    assert.ok(posted.startsWith(MARKER) && posted.includes(`/o/r/${a.commit}/101.light.head.png`), "the comment links the new commit");
    // The next push: the old commit is the parent (nothing is forced), and the one comment is edited.
    // Planted: a person's comment that starts as CI's does (id 3) is not CI's to edit.
    const bot = { login: BOT }, person = { login: "someone" };
    const again = github({ pulls: [pr()], ref: { object: { sha: "old" } }, comments: [{ id: 1, body: "a person's comment", user: person }, { id: 3, body: `${MARKER}\nmine`, user: person }, { id: 2, body: `${MARKER}\nold`, user: bot }] });
    const b = published(again, dir);
    assert.equal(b.comment, "updated");
    assert.deepEqual(again.did("POST", /git\/commits$/)[0][2].parents, ["old"]);
    assert.deepEqual(again.did("PATCH", /git\/refs\/shots\/pr-7$/)[0][2], { sha: b.commit });
    assert.equal(again.did("POST", /git\/refs$/).length, 0);
    assert.equal(again.did("PATCH", /issues\/comments\/2$/).length, 1);
    assert.equal(again.did("POST", /issues\/7\/comments$/).length, 0, "one comment per pull request");
    assert.equal(again.did("PATCH", /issues\/comments\/3$/).length, 0, "a person's comment is never edited");
    const planted = github({ pulls: [pr()], comments: [{ id: 3, body: `${MARKER}\nmine`, user: person }] });
    assert.equal(published(planted, dir).comment, "created");
    assert.deepEqual([planted.did("PATCH", /issues\/comments/).length, planted.did("POST", /issues\/7\/comments$/).length], [0, 1]);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("the publisher writes nothing for a stale run or an empty one, deletes the ref of a pull request closed unmerged, and keeps a merged one's", () => {
  const dir = tmp();
  try {
    const writes = (gh) => gh.calls.filter(([m]) => m !== "GET");
    fs.writeFileSync(path.join(dir, "101.light.head.png"), PNG);
    const stale = github({ pulls: [pr({ head: { sha: "newer" } })] });
    assert.equal(published(stale, dir).did, "nothing");
    assert.deepEqual(writes(stale), [], "a newer push publishes its own");
    const none = github({ pulls: [] });
    assert.equal(published(none, dir).did, "nothing");
    const empty = github({ pulls: [pr()] });
    assert.equal(published(empty, path.join(dir, "no-artifact")).did, "nothing");
    assert.deepEqual(writes(empty), [], "a run that rendered nothing leaves the comment as it was");
    const closed = github({ pulls: [pr({ state: "closed" })] });
    assert.deepEqual(published(closed, dir), { did: "pruned", ref: "refs/shots/pr-7", pr: 7 });
    assert.deepEqual(writes(closed), [["DELETE", "repos/o/r/git/refs/shots/pr-7", undefined]]);
    const merged = github({ pulls: [pr({ state: "closed", merged_at: "2026-01-01T00:00:00Z" })] });
    assert.equal(published(merged, dir).did, "nothing");
    assert.deepEqual(writes(merged), [], "a merged pull request's shots are its record");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("a throwaway profile for a script never points at the machine's own home or data", () => {
  const dir = tmp();
  try {
    const env = scriptWorld({ world: dir, repo: ROOT, text: "quit\n", base: { SystemRoot: "C:\\Windows", HOME: "/home/someone", SEQUENCE_DATA: "/home/someone/data", KEEP: "1" } });
    for (const k of ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "SEQUENCE_DEBUG_PROFILE", "SEQUENCE_DATA", "SEQUENCE_SCRIPT", "SEQUENCE_SCRIPT_OUT"]) assert.ok(path.resolve(env[k]).startsWith(path.resolve(dir)), `${k}: ${env[k]}`);
    assert.equal(env.KEEP, "1");
    assert.equal(env.PATH.split(path.delimiter)[0], path.join(dir, "bin"));
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("the pull request template's own example is inside a comment: an untouched template asks for no shot", () => {
  const template = fs.readFileSync(path.join(ROOT, ".github", "pull_request_template.md"), "utf8");
  assert.match(template, /```shots\n\s*101\n/, "the template shows the block");
  assert.deepEqual(parseShots(template), { shots: [], errors: [] });
  assert.equal(fs.existsSync(path.join(ROOT, "tests/fixtures/shots/home.txt")), true, "the script the docs name is there");
});
