// Guard for ticket #387: the hosted Cloudflare Pages build runs a command stored in
// its dashboard that was written before #230 deleted the paths it touches
// (site-nova/build.mjs, the root install scripts, app/ui). These files are the compat
// surface that keeps that stored command green; delete one and the hosted build goes
// red again. The repo-side contract (npm ci + npm run pages:build in site/) is covered
// by site/tests/cloudflare.test.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const COMPAT = [
  "install.sh",
  "install.ps1",
  "package.json",
  "package-lock.json",
  "site-nova/build.mjs",
  "site-nova/public/install.sh",
  "site-nova/public/install.ps1",
  "app/ui/package.json",
  "app/ui/package-lock.json",
];

test("every compat path the stored Pages command can touch is present", () => {
  for (const rel of COMPAT) {
    assert.ok(fs.existsSync(path.join(ROOT, rel)), `${rel} is gone — the stored Pages build command will fail again`);
  }
});

test("site-nova/build.mjs refreshes public from the root installers and exits 0", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "nova-compat-"));
  try {
    fs.mkdirSync(path.join(tmp, "site-nova"), { recursive: true });
    fs.copyFileSync(path.join(ROOT, "site-nova/build.mjs"), path.join(tmp, "site-nova", "build.mjs"));
    for (const n of ["install.sh", "install.ps1"]) fs.writeFileSync(path.join(tmp, n), `# stub ${n}`);
    const r = spawnSync(process.execPath, [path.join(tmp, "site-nova", "build.mjs")], { encoding: "utf8", windowsHide: true });
    assert.equal(r.status, 0, `${r.stderr}${r.stdout}`);
    for (const n of ["install.sh", "install.ps1"]) {
      assert.equal(fs.readFileSync(path.join(tmp, "site-nova", "public", n), "utf8"), `# stub ${n}`);
    }
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("the committed site-nova installer copies match the root stubs the shim refreshes", () => {
  const text = (p) => fs.readFileSync(p, "utf8").replace(/\r\n/g, "\n");
  for (const n of ["install.sh", "install.ps1"]) {
    assert.equal(
      text(path.join(ROOT, "site-nova", "public", n)),
      text(path.join(ROOT, n)),
      `site-nova/public/${n} is stale: run node site-nova/build.mjs`,
    );
  }
});

test("the root and app/ui stubs delegate instead of building anything", () => {
  const root = JSON.parse(fs.readFileSync(path.join(ROOT, "package.json"), "utf8"));
  const lock = JSON.parse(fs.readFileSync(path.join(ROOT, "package-lock.json"), "utf8"));
  assert.equal(lock.name, root.name, "npm ci at the root checks the lockfile name");
  assert.equal(Object.keys(root.dependencies ?? {}).length + Object.keys(root.devDependencies ?? {}).length, 0, "no deps: npm ci stays instant and offline");
  for (const s of ["build", "pages:build"]) assert.match(root.scripts[s], /site/, `${s} delegates to the site build`);
  assert.doesNotMatch(JSON.stringify(root.scripts), /src-tauri/, "no retired app wiring");
  const appui = JSON.parse(fs.readFileSync(path.join(ROOT, "app/ui/package.json"), "utf8"));
  assert.equal(Object.keys(appui.dependencies ?? {}).length + Object.keys(appui.devDependencies ?? {}).length, 0, "npm ci on app/ui stays a no-op");
});
